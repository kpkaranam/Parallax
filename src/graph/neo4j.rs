use std::collections::HashMap;

use async_trait::async_trait;
use neo4rs::{query, BoltList, BoltMap, BoltString, BoltType, Graph};

use crate::graph::archive::{
    ArchivedSnapshot, Provenance, ResourceVersion, SnapshotArchive, SnapshotContents,
    SnapshotSummaryRow,
};
use crate::graph::{GraphError, GraphStore};
use crate::model::{
    CanonicalResource, CanonicalType, Edge, EdgeType, GraphSnapshot, OrgNode, OrgNodeKind,
    ResourceState,
};

pub struct Neo4jGraphStore {
    graph: Graph,
}

impl Neo4jGraphStore {
    pub async fn connect(uri: &str, user: &str, password: &str) -> Result<Self, GraphError> {
        let graph = Graph::new(uri, user, password)
            .await
            .map_err(|e| GraphError::Backend(e.to_string()))?;
        graph
            .run(query(
                "CREATE CONSTRAINT resource_native_id IF NOT EXISTS \
                 FOR (r:Resource) REQUIRE r.native_id IS UNIQUE",
            ))
            .await
            .map_err(backend)?;
        Ok(Self { graph })
    }

    /// Execute a raw Cypher statement and discard results.
    /// Used by tests and migrations.
    pub async fn run_raw(&self, cypher: &str) -> Result<(), GraphError> {
        self.graph.run(query(cypher)).await.map_err(backend)
    }
}

fn backend(e: impl std::fmt::Display) -> GraphError {
    GraphError::Backend(e.to_string())
}

/// Serialize an enum that serializes to a plain string, returning the bare string.
fn enum_to_string<T: serde::Serialize>(v: &T) -> Result<String, GraphError> {
    serde_json::to_value(v)
        .map_err(backend)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| GraphError::Backend("expected string-serializable enum".into()))
}

fn enum_from_string<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, GraphError> {
    serde_json::from_value(serde_json::Value::String(s.to_owned())).map_err(backend)
}

/// Build a Bolt map for one resource row (used in UNWIND batch queries).
fn resource_to_bolt_map(r: &CanonicalResource) -> Result<BoltType, GraphError> {
    let mut m = BoltMap::default();
    m.put(
        BoltString::new("native_id"),
        BoltType::String(BoltString::new(&r.native_id)),
    );
    m.put(
        BoltString::new("canonical_type"),
        BoltType::String(BoltString::new(&enum_to_string(&r.canonical_type)?)),
    );
    m.put(
        BoltString::new("provider"),
        BoltType::String(BoltString::new(&r.provider)),
    );
    m.put(
        BoltString::new("account_id"),
        BoltType::String(BoltString::new(&r.account_id)),
    );
    m.put(
        BoltString::new("region"),
        BoltType::String(BoltString::new(&r.region)),
    );
    m.put(
        BoltString::new("name"),
        BoltType::String(BoltString::new(&r.name)),
    );
    m.put(
        BoltString::new("properties"),
        BoltType::String(BoltString::new(&r.properties.to_string())),
    );
    m.put(
        BoltString::new("snapshot_id"),
        BoltType::String(BoltString::new(&r.snapshot_id)),
    );
    m.put(
        BoltString::new("state"),
        BoltType::String(BoltString::new(&enum_to_string(&r.state)?)),
    );
    m.put(
        BoltString::new("discovered_at"),
        BoltType::String(BoltString::new(&r.discovered_at)),
    );
    Ok(BoltType::Map(m))
}

/// Build a Bolt map for one edge row (used in UNWIND batch queries).
fn edge_to_bolt_map(e: &Edge, snapshot_id: &str) -> BoltType {
    let mut m = BoltMap::default();
    m.put(
        BoltString::new("from"),
        BoltType::String(BoltString::new(&e.from_native_id)),
    );
    m.put(
        BoltString::new("to"),
        BoltType::String(BoltString::new(&e.to_native_id)),
    );
    m.put(
        BoltString::new("snapshot_id"),
        BoltType::String(BoltString::new(snapshot_id)),
    );
    BoltType::Map(m)
}

#[async_trait]
impl GraphStore for Neo4jGraphStore {
    async fn upsert_resources(&self, resources: &[CanonicalResource]) -> Result<(), GraphError> {
        if resources.is_empty() {
            return Ok(());
        }

        // Group by canonical_type so we can bake the label into the Cypher string
        // (Neo4j labels cannot be parameterized).
        let mut by_type: HashMap<CanonicalType, Vec<&CanonicalResource>> = HashMap::new();
        for r in resources {
            by_type.entry(r.canonical_type).or_default().push(r);
        }

        let mut txn = self.graph.start_txn().await.map_err(backend)?;
        for (ct, group) in by_type {
            let other_labels = CanonicalType::ALL
                .iter()
                .filter(|c| **c != ct)
                .map(|c| c.neo4j_label())
                .collect::<Vec<_>>()
                .join(":");
            let cypher = format!(
                "UNWIND $rows AS row \
                 MERGE (r:Resource {{ native_id: row.native_id }}) \
                 SET r:{label}, \
                     r.canonical_type = row.canonical_type, \
                     r.provider = row.provider, \
                     r.account_id = row.account_id, \
                     r.region = row.region, \
                     r.name = row.name, \
                     r.properties = row.properties, \
                     r.snapshot_id = row.snapshot_id, \
                     r.state = row.state, \
                     r.discovered_at = row.discovered_at \
                 REMOVE r:{others}",
                label = ct.neo4j_label(),
                others = other_labels,
            );

            let mut list = BoltList::with_capacity(group.len());
            for r in group {
                list.push(resource_to_bolt_map(r)?);
            }

            txn.run(query(&cypher).param("rows", BoltType::List(list)))
                .await
                .map_err(backend)?;
        }
        txn.commit().await.map_err(backend)
    }

    async fn upsert_edges(&self, edges: &[Edge], snapshot_id: &str) -> Result<(), GraphError> {
        if edges.is_empty() {
            return Ok(());
        }

        // Group by edge_type so we can bake the relationship name into the Cypher string.
        let mut by_type: HashMap<EdgeType, Vec<&Edge>> = HashMap::new();
        for e in edges {
            by_type.entry(e.edge_type).or_default().push(e);
        }

        let mut txn = self.graph.start_txn().await.map_err(backend)?;
        for (et, group) in by_type {
            let cypher = format!(
                "UNWIND $rows AS row \
                 MATCH (a:Resource {{ native_id: row.from }}), (b:Resource {{ native_id: row.to }}) \
                 MERGE (a)-[e:{rel}]->(b) \
                 SET e.snapshot_id = row.snapshot_id",
                rel = et.cypher_name(),
            );

            let mut list = BoltList::with_capacity(group.len());
            for e in group {
                list.push(edge_to_bolt_map(e, snapshot_id));
            }

            txn.run(query(&cypher).param("rows", BoltType::List(list)))
                .await
                .map_err(backend)?;
        }
        txn.commit().await.map_err(backend)
    }

    async fn sweep_stale_edges(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError> {
        let mut skip_list = BoltList::with_capacity(skip_account_ids.len());
        for id in skip_account_ids {
            skip_list.push(BoltType::String(BoltString::new(id)));
        }
        let mut rows = self
            .graph
            .execute(
                // Count before deleting: referencing `e` in RETURN after DELETE
                // is implementation-defined. Collect, count, then delete.
                query(
                    "MATCH (a:Resource)-[e]->(b:Resource) \
                     WHERE coalesce(e.snapshot_id, '') <> $sid \
                       AND NOT a.account_id IN $skip \
                       AND NOT b.account_id IN $skip \
                     WITH collect(e) AS stale \
                     FOREACH (rel IN stale | DELETE rel) \
                     RETURN size(stale) AS n",
                )
                .param("sid", snapshot_id)
                .param("skip", BoltType::List(skip_list)),
            )
            .await
            .map_err(backend)?;
        let n: i64 = match rows.next().await.map_err(backend)? {
            Some(row) => row.get("n").map_err(backend)?,
            None => 0,
        };
        Ok(n as usize)
    }

    async fn get_graph(&self) -> Result<GraphSnapshot, GraphError> {
        let mut nodes = Vec::new();
        let mut rows = self
            .graph
            .execute(query(
                "MATCH (r:Resource) RETURN r.native_id AS native_id, \
                 r.canonical_type AS canonical_type, r.provider AS provider, \
                 r.account_id AS account_id, r.region AS region, r.name AS name, \
                 r.properties AS properties, r.snapshot_id AS snapshot_id, \
                 r.state AS state, r.discovered_at AS discovered_at \
                 ORDER BY native_id",
            ))
            .await
            .map_err(backend)?;
        while let Some(row) = rows.next().await.map_err(backend)? {
            let canonical_type: String = row.get("canonical_type").map_err(backend)?;
            let state: String = row.get("state").map_err(backend)?;
            let properties: String = row.get("properties").map_err(backend)?;
            nodes.push(CanonicalResource {
                canonical_type: enum_from_string::<CanonicalType>(&canonical_type)?,
                provider: row.get("provider").map_err(backend)?,
                native_id: row.get("native_id").map_err(backend)?,
                account_id: row.get("account_id").map_err(backend)?,
                region: row.get("region").map_err(backend)?,
                name: row.get("name").map_err(backend)?,
                properties: serde_json::from_str(&properties).map_err(backend)?,
                snapshot_id: row.get("snapshot_id").map_err(backend)?,
                state: enum_from_string::<ResourceState>(&state)?,
                discovered_at: row.get("discovered_at").map_err(backend)?,
            });
        }

        let mut edges = Vec::new();
        let mut rows = self
            .graph
            .execute(query(
                "MATCH (a:Resource)-[e]->(b:Resource) \
                 RETURN a.native_id AS from, type(e) AS edge_type, b.native_id AS to \
                 ORDER BY from, to, edge_type",
            ))
            .await
            .map_err(backend)?;
        while let Some(row) = rows.next().await.map_err(backend)? {
            let edge_type: String = row.get("edge_type").map_err(backend)?;
            match enum_from_string::<EdgeType>(&edge_type) {
                Ok(et) => edges.push(Edge {
                    from_native_id: row.get("from").map_err(backend)?,
                    to_native_id: row.get("to").map_err(backend)?,
                    edge_type: et,
                }),
                Err(_) => {
                    tracing::warn!(rel = %edge_type, "skipping unknown relationship type");
                    continue;
                }
            }
        }

        // Fetch org nodes (Organization / OrgUnit / CloudAccount) — not :Resource.
        let mut org_nodes = Vec::new();
        let mut rows = self
            .graph
            .execute(query(
                "MATCH (o) WHERE o:Organization OR o:OrgUnit OR o:CloudAccount \
                 RETURN o.native_id AS native_id, o.kind AS kind, \
                        o.name AS name, o.parent_native_id AS parent_native_id \
                 ORDER BY native_id",
            ))
            .await
            .map_err(backend)?;
        while let Some(row) = rows.next().await.map_err(backend)? {
            let kind_str: String = row.get("kind").map_err(backend)?;
            let kind: OrgNodeKind = enum_from_string(&kind_str)?;
            let parent_native_id: Option<String> = row.get("parent_native_id").ok();
            org_nodes.push(OrgNode {
                kind,
                native_id: row.get("native_id").map_err(backend)?,
                name: row.get("name").map_err(backend)?,
                parent_native_id,
            });
        }

        // CloudAccount → Resource containment, kept out of `edges`.
        let mut account_edges = Vec::new();
        let mut rows = self
            .graph
            .execute(query(
                "MATCH (a:CloudAccount)-[:CONTAINS]->(b:Resource) \
                 RETURN a.native_id AS from, b.native_id AS to \
                 ORDER BY from, to",
            ))
            .await
            .map_err(backend)?;
        while let Some(row) = rows.next().await.map_err(backend)? {
            account_edges.push(Edge {
                from_native_id: row.get("from").map_err(backend)?,
                to_native_id: row.get("to").map_err(backend)?,
                edge_type: EdgeType::Contains,
            });
        }

        Ok(GraphSnapshot {
            nodes,
            edges,
            org_nodes,
            account_edges,
        })
    }

    async fn upsert_org_tree(&self, nodes: &[OrgNode]) -> Result<(), GraphError> {
        if nodes.is_empty() {
            return Ok(());
        }

        // Group by kind so we can bake the label into the Cypher string.
        let mut by_kind: HashMap<OrgNodeKind, Vec<&OrgNode>> = HashMap::new();
        for n in nodes {
            by_kind.entry(n.kind).or_default().push(n);
        }

        let mut txn = self.graph.start_txn().await.map_err(backend)?;
        for (kind, group) in &by_kind {
            let label = kind.neo4j_label();
            let kind_str = enum_to_string(kind)?;
            let cypher = format!(
                "UNWIND $rows AS row \
                 MERGE (o:{label} {{ native_id: row.native_id }}) \
                 SET o.kind = row.kind, o.name = row.name, \
                     o.parent_native_id = row.parent_native_id",
            );
            let mut list = BoltList::with_capacity(group.len());
            for n in group {
                let mut m = BoltMap::default();
                m.put(
                    BoltString::new("native_id"),
                    BoltType::String(BoltString::new(&n.native_id)),
                );
                m.put(
                    BoltString::new("kind"),
                    BoltType::String(BoltString::new(&kind_str)),
                );
                m.put(
                    BoltString::new("name"),
                    BoltType::String(BoltString::new(&n.name)),
                );
                match &n.parent_native_id {
                    Some(p) => m.put(
                        BoltString::new("parent_native_id"),
                        BoltType::String(BoltString::new(p)),
                    ),
                    None => m.put(
                        BoltString::new("parent_native_id"),
                        BoltType::Null(neo4rs::BoltNull {}),
                    ),
                }
                list.push(BoltType::Map(m));
            }
            txn.run(query(&cypher).param("rows", BoltType::List(list)))
                .await
                .map_err(backend)?;
        }

        // Create CONTAINS edges between org nodes.
        // Collect parent-child pairs where both exist in this batch.
        let native_ids: std::collections::HashSet<&str> =
            nodes.iter().map(|n| n.native_id.as_str()).collect();
        let parent_child_pairs: Vec<(&str, &str)> = nodes
            .iter()
            .filter_map(|n| {
                n.parent_native_id.as_deref().and_then(|p| {
                    if native_ids.contains(p) {
                        Some((p, n.native_id.as_str()))
                    } else {
                        None
                    }
                })
            })
            .collect();

        if !parent_child_pairs.is_empty() {
            let mut list = BoltList::with_capacity(parent_child_pairs.len());
            for (parent, child) in parent_child_pairs {
                let mut m = BoltMap::default();
                m.put(
                    BoltString::new("parent"),
                    BoltType::String(BoltString::new(parent)),
                );
                m.put(
                    BoltString::new("child"),
                    BoltType::String(BoltString::new(child)),
                );
                list.push(BoltType::Map(m));
            }
            txn.run(
                query(
                    "UNWIND $rows AS row \
                     MATCH (p { native_id: row.parent }), (c { native_id: row.child }) \
                     WHERE (p:Organization OR p:OrgUnit OR p:CloudAccount) \
                       AND (c:Organization OR c:OrgUnit OR c:CloudAccount) \
                     MERGE (p)-[:CONTAINS]->(c)",
                )
                .param("rows", BoltType::List(list)),
            )
            .await
            .map_err(backend)?;
        }

        txn.commit().await.map_err(backend)
    }

    async fn upsert_account_edges(&self, edges: &[Edge]) -> Result<(), GraphError> {
        if edges.is_empty() {
            return Ok(());
        }
        // All edges here are CONTAINS from CloudAccount → Resource.
        let mut list = BoltList::with_capacity(edges.len());
        for e in edges {
            let mut m = BoltMap::default();
            m.put(
                BoltString::new("from"),
                BoltType::String(BoltString::new(&e.from_native_id)),
            );
            m.put(
                BoltString::new("to"),
                BoltType::String(BoltString::new(&e.to_native_id)),
            );
            list.push(BoltType::Map(m));
        }
        self.graph
            .run(
                query(
                    "UNWIND $rows AS row \
                     MATCH (a:CloudAccount { native_id: row.from }), \
                           (b:Resource { native_id: row.to }) \
                     MERGE (a)-[:CONTAINS]->(b)",
                )
                .param("rows", BoltType::List(list)),
            )
            .await
            .map_err(backend)
    }

    // Runs as a single Cypher statement, which Neo4j executes atomically.
    // Cross-call atomicity with upsert_resources is a lifecycle property:
    // a crash between upsert and stale-marking is healed by the next run.
    async fn mark_stale_except(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError> {
        let active = enum_to_string(&ResourceState::Active)?;
        let stale = enum_to_string(&ResourceState::Stale)?;
        // Build a BoltList of account_id strings for the NOT IN clause.
        let mut skip_list = BoltList::with_capacity(skip_account_ids.len());
        for id in skip_account_ids {
            skip_list.push(BoltType::String(BoltString::new(id)));
        }
        let mut rows = self
            .graph
            .execute(
                // snapshot_id IS NULL: nodes created out-of-band (run_raw,
                // external tools) must also age out.
                // Accounts whose collectors failed this run are skipped —
                // their resources' absence from the snapshot proves nothing.
                query(
                    "MATCH (r:Resource) \
                     WHERE (r.snapshot_id IS NULL OR r.snapshot_id <> $sid) \
                       AND r.state = $active \
                       AND NOT r.account_id IN $skip \
                     SET r.state = $stale RETURN count(r) AS n",
                )
                .param("sid", snapshot_id)
                .param("active", active)
                .param("stale", stale)
                .param("skip", BoltType::List(skip_list)),
            )
            .await
            .map_err(backend)?;
        let n: i64 = match rows.next().await.map_err(backend)? {
            Some(row) => row.get("n").map_err(backend)?,
            None => 0,
        };
        Ok(n as usize)
    }
}

// ---------------------------------------------------------------------------
// M6a: SnapshotArchive implementation for Neo4jGraphStore
//
// Data model (separate from live :Resource nodes):
//   (:SnapVersion { version_id, canonical_type, provider, account_id,
//                   region, name, properties })   -- MERGE-deduped
//   (:Snapshot { snapshot_id, discovered_at, covered, skipped, edges })
//       where covered/skipped/edges are JSON strings
//   (:Snapshot)-[:HAS { native_id }]->(:SnapVersion)
//
// Live-graph queries (MATCH (r:Resource) …) never touch :Snapshot/:SnapVersion
// and vice-versa, so there is no interference.
// ---------------------------------------------------------------------------

#[async_trait]
impl SnapshotArchive for Neo4jGraphStore {
    async fn write_snapshot(
        &self,
        snapshot: ArchivedSnapshot,
        max_snapshots: usize,
    ) -> Result<usize, GraphError> {
        // 1. MERGE-dedup each SnapVersion (content-addressed; noop if already present).
        if !snapshot.resources.is_empty() {
            let mut versions_list = BoltList::with_capacity(snapshot.resources.len());
            for r in &snapshot.resources {
                let v = ResourceVersion::from_resource(r);
                let ct_str = enum_to_string(&v.canonical_type)?;
                let props_str = v.properties.to_string();
                let mut m = BoltMap::default();
                m.put(
                    BoltString::new("vid"),
                    BoltType::String(BoltString::new(&v.version_id)),
                );
                m.put(
                    BoltString::new("ct"),
                    BoltType::String(BoltString::new(&ct_str)),
                );
                m.put(
                    BoltString::new("provider"),
                    BoltType::String(BoltString::new(&v.provider)),
                );
                m.put(
                    BoltString::new("account_id"),
                    BoltType::String(BoltString::new(&v.account_id)),
                );
                m.put(
                    BoltString::new("region"),
                    BoltType::String(BoltString::new(&v.region)),
                );
                m.put(
                    BoltString::new("name"),
                    BoltType::String(BoltString::new(&v.name)),
                );
                m.put(
                    BoltString::new("properties"),
                    BoltType::String(BoltString::new(&props_str)),
                );
                versions_list.push(BoltType::Map(m));
            }
            self.graph
                .run(
                    query(
                        "UNWIND $rows AS row \
                         MERGE (v:SnapVersion {version_id: row.vid}) \
                         ON CREATE SET v.canonical_type = row.ct, \
                                       v.provider = row.provider, \
                                       v.account_id = row.account_id, \
                                       v.region = row.region, \
                                       v.name = row.name, \
                                       v.properties = row.properties",
                    )
                    .param("rows", BoltType::List(versions_list)),
                )
                .await
                .map_err(backend)?;
        }

        // 2. CREATE the :Snapshot node (covered/skipped/edges stored as JSON strings).
        let covered_str =
            serde_json::to_string(&snapshot.provenance.covered_account_ids).map_err(backend)?;
        let skipped_str =
            serde_json::to_string(&snapshot.provenance.skipped_account_ids).map_err(backend)?;
        let edges_str = serde_json::to_string(&snapshot.edges).map_err(backend)?;
        self.graph
            .run(
                query(
                    "CREATE (s:Snapshot {snapshot_id: $sid, discovered_at: $ts, \
                                         covered: $covered, skipped: $skipped, edges: $edges})",
                )
                .param("sid", snapshot.snapshot_id.as_str())
                .param("ts", snapshot.discovered_at.as_str())
                .param("covered", covered_str.as_str())
                .param("skipped", skipped_str.as_str())
                .param("edges", edges_str.as_str()),
            )
            .await
            .map_err(backend)?;

        // 3. CREATE :HAS edges from :Snapshot to each :SnapVersion.
        if !snapshot.resources.is_empty() {
            let mut entries_list = BoltList::with_capacity(snapshot.resources.len());
            for r in &snapshot.resources {
                let vid = crate::graph::archive::version_id(r);
                let mut m = BoltMap::default();
                m.put(
                    BoltString::new("sid"),
                    BoltType::String(BoltString::new(&snapshot.snapshot_id)),
                );
                m.put(
                    BoltString::new("vid"),
                    BoltType::String(BoltString::new(&vid)),
                );
                m.put(
                    BoltString::new("native_id"),
                    BoltType::String(BoltString::new(&r.native_id)),
                );
                entries_list.push(BoltType::Map(m));
            }
            self.graph
                .run(
                    query(
                        "UNWIND $rows AS row \
                         MATCH (s:Snapshot {snapshot_id: row.sid}), \
                               (v:SnapVersion {version_id: row.vid}) \
                         CREATE (s)-[:HAS {native_id: row.native_id}]->(v)",
                    )
                    .param("rows", BoltType::List(entries_list)),
                )
                .await
                .map_err(backend)?;
        }

        // 4. Prune oldest snapshots beyond max_snapshots.
        //    First statement: collect the old ones, delete them, return count.
        //    Second statement: GC orphaned :SnapVersion nodes.
        let max_i64 = max_snapshots as i64;
        let mut rows = self
            .graph
            .execute(
                query(
                    "MATCH (s:Snapshot) \
                     WITH s ORDER BY s.discovered_at DESC SKIP $max \
                     WITH collect(s) AS old \
                     FOREACH (x IN old | DETACH DELETE x) \
                     RETURN size(old) AS pruned",
                )
                .param("max", max_i64),
            )
            .await
            .map_err(backend)?;
        let pruned: i64 = match rows.next().await.map_err(backend)? {
            Some(row) => row.get("pruned").map_err(backend)?,
            None => 0,
        };

        // GC orphaned SnapVersion nodes (no incoming :HAS from any remaining :Snapshot).
        self.graph
            .run(query(
                "MATCH (v:SnapVersion) WHERE NOT (v)<-[:HAS]-(:Snapshot) DETACH DELETE v",
            ))
            .await
            .map_err(backend)?;

        Ok(pruned as usize)
    }

    async fn list_snapshots(&self) -> Result<Vec<SnapshotSummaryRow>, GraphError> {
        let mut rows = self
            .graph
            .execute(query(
                "MATCH (s:Snapshot) \
                 OPTIONAL MATCH (s)-[h:HAS]->() \
                 WITH s, count(h) AS resources \
                 RETURN s.snapshot_id AS snapshot_id, \
                        s.discovered_at AS discovered_at, \
                        resources \
                 ORDER BY s.discovered_at DESC",
            ))
            .await
            .map_err(backend)?;
        let mut result = Vec::new();
        while let Some(row) = rows.next().await.map_err(backend)? {
            let resources: i64 = row.get("resources").map_err(backend)?;
            result.push(SnapshotSummaryRow {
                snapshot_id: row.get("snapshot_id").map_err(backend)?,
                discovered_at: row.get("discovered_at").map_err(backend)?,
                resources: resources as usize,
            });
        }
        Ok(result)
    }

    async fn get_snapshot_resources(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<SnapshotContents>, GraphError> {
        let mut rows = self
            .graph
            .execute(
                query(
                    "MATCH (s:Snapshot {snapshot_id: $sid}) \
                     OPTIONAL MATCH (s)-[h:HAS]->(v:SnapVersion) \
                     RETURN s.discovered_at AS discovered_at, \
                            s.covered AS covered, \
                            s.skipped AS skipped, \
                            s.edges AS edges, \
                            collect({native_id: h.native_id, \
                                     canonical_type: v.canonical_type, \
                                     provider: v.provider, \
                                     account_id: v.account_id, \
                                     region: v.region, \
                                     name: v.name, \
                                     properties: v.properties}) AS items",
                )
                .param("sid", snapshot_id),
            )
            .await
            .map_err(backend)?;

        let row = match rows.next().await.map_err(backend)? {
            Some(r) => r,
            None => return Ok(None),
        };

        let discovered_at: String = row.get("discovered_at").map_err(backend)?;
        let covered_str: String = row.get("covered").map_err(backend)?;
        let skipped_str: String = row.get("skipped").map_err(backend)?;
        let edges_str: String = row.get("edges").map_err(backend)?;

        let covered_account_ids: Vec<String> =
            serde_json::from_str(&covered_str).map_err(backend)?;
        let skipped_account_ids: Vec<String> =
            serde_json::from_str(&skipped_str).map_err(backend)?;
        let edges: Vec<Edge> = serde_json::from_str(&edges_str).map_err(backend)?;

        // Extract the `items` list — each item is a map from collect().
        // BoltMap.value is HashMap<BoltString, BoltType> with BoltString: Borrow<str>,
        // so we can look up with &str directly via map.value.get("key").
        let items_bolt: BoltList = row.get("items").map_err(backend)?;
        let mut resources = Vec::with_capacity(items_bolt.len());

        /// Pull a String out of a BoltMap field, or return a Backend error.
        fn bolt_str(map: &BoltMap, key: &str) -> Result<String, GraphError> {
            match map.value.get(key) {
                Some(BoltType::String(s)) => Ok(s.value.clone()),
                Some(_) => Err(GraphError::Backend(format!(
                    "unexpected type for field '{key}' in snapshot item"
                ))),
                None => Err(GraphError::Backend(format!(
                    "missing field '{key}' in snapshot item"
                ))),
            }
        }

        for item in items_bolt.iter() {
            // Each item is a BoltMap produced by collect({…}).
            let map = match item {
                BoltType::Map(m) => m,
                _ => {
                    return Err(GraphError::Backend(
                        "unexpected item type in snapshot items list".into(),
                    ))
                }
            };

            // native_id may be Null when the OPTIONAL MATCH found no :SnapVersion
            // (i.e., the :Snapshot has zero resources). In that case collect()
            // returns a single-element list with all-null fields. Skip it.
            match map.value.get("native_id") {
                Some(BoltType::Null(_)) | None => continue, // zero-resource snapshot
                Some(BoltType::String(_)) => {}             // proceed below
                Some(_) => {
                    return Err(GraphError::Backend(
                        "unexpected native_id type in snapshot item".into(),
                    ))
                }
            }
            let native_id = bolt_str(map, "native_id")?;
            let ct_str = bolt_str(map, "canonical_type")?;
            let provider = bolt_str(map, "provider")?;
            let account_id = bolt_str(map, "account_id")?;
            let region = bolt_str(map, "region")?;
            let name = bolt_str(map, "name")?;
            let props_str = bolt_str(map, "properties")?;

            let canonical_type = enum_from_string::<CanonicalType>(&ct_str)?;
            let properties: serde_json::Value =
                serde_json::from_str(&props_str).map_err(backend)?;

            resources.push(CanonicalResource {
                canonical_type,
                provider,
                native_id,
                account_id,
                region,
                name,
                properties,
                snapshot_id: snapshot_id.to_string(),
                state: ResourceState::Active,
                discovered_at: discovered_at.clone(),
            });
        }

        Ok(Some(SnapshotContents {
            snapshot_id: snapshot_id.to_string(),
            discovered_at,
            provenance: Provenance {
                covered_account_ids,
                skipped_account_ids,
            },
            resources,
            edges,
        }))
    }

    async fn diff(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Option<crate::graph::archive::SnapshotDiff>, GraphError> {
        let (Some(a), Some(b)) = (
            self.get_snapshot_resources(from).await?,
            self.get_snapshot_resources(to).await?,
        ) else {
            return Ok(None);
        };
        Ok(Some(crate::graph::archive::diff_contents(&a, &b)))
    }
}
