use std::collections::BTreeMap;
use std::sync::RwLock;

use async_trait::async_trait;

use crate::graph::archive::{
    ArchivedSnapshot, Provenance, ResourceVersion, SnapshotArchive, SnapshotContents,
    SnapshotSummaryRow,
};
use crate::graph::{GraphError, GraphStore};
use crate::model::{CanonicalResource, Edge, GraphSnapshot, OrgNode, ResourceState};

#[derive(Clone)]
struct StoredManifest {
    snapshot_id: String,
    discovered_at: String,
    provenance: Provenance,
    /// (native_id, version_id), insertion order = chronological.
    entries: Vec<(String, String)>,
    edges: Vec<crate::model::Edge>,
}

#[derive(Default)]
pub struct InMemoryGraphStore {
    nodes: RwLock<BTreeMap<String, CanonicalResource>>,
    /// Edge identity (from, to, type) → snapshot_id of last observation.
    edges: RwLock<BTreeMap<Edge, String>>,
    /// Org hierarchy nodes keyed by native_id.
    org_nodes: RwLock<BTreeMap<String, OrgNode>>,
    /// CloudAccount→Resource containment edges (stored separately from resource→resource edges).
    account_edges: RwLock<BTreeMap<Edge, ()>>,
    // M6a snapshot archive (separate from the live graph above).
    versions: RwLock<std::collections::HashMap<String, ResourceVersion>>,
    manifests: RwLock<Vec<StoredManifest>>,
}

impl InMemoryGraphStore {
    /// Test helper: number of deduplicated resource versions retained.
    pub fn version_count(&self) -> usize {
        self.versions.read().unwrap().len()
    }
}

#[async_trait]
impl SnapshotArchive for InMemoryGraphStore {
    async fn write_snapshot(
        &self,
        snapshot: ArchivedSnapshot,
        max_snapshots: usize,
    ) -> Result<usize, GraphError> {
        // 1. Dedup versions + build manifest entries.
        let mut entries = Vec::with_capacity(snapshot.resources.len());
        {
            let mut versions = self.versions.write().unwrap();
            for r in &snapshot.resources {
                let v = ResourceVersion::from_resource(r);
                entries.push((r.native_id.clone(), v.version_id.clone()));
                versions.entry(v.version_id.clone()).or_insert(v);
            }
        }
        // 2. Append manifest (lock released before step 3).
        {
            let mut manifests = self.manifests.write().unwrap();
            manifests.push(StoredManifest {
                snapshot_id: snapshot.snapshot_id,
                discovered_at: snapshot.discovered_at,
                provenance: snapshot.provenance,
                entries,
                edges: snapshot.edges,
            });
        }
        // 3. Prune oldest beyond the cap, then GC orphaned versions.
        let mut pruned = 0;
        {
            let mut manifests = self.manifests.write().unwrap();
            while manifests.len() > max_snapshots {
                manifests.remove(0); // oldest (insertion order)
                pruned += 1;
            }
            if pruned > 0 {
                let referenced: std::collections::HashSet<String> = manifests
                    .iter()
                    .flat_map(|m| m.entries.iter().map(|(_, vid)| vid.clone()))
                    .collect();
                self.versions
                    .write()
                    .unwrap()
                    .retain(|vid, _| referenced.contains(vid));
            }
        }
        Ok(pruned)
    }

    async fn list_snapshots(&self) -> Result<Vec<SnapshotSummaryRow>, GraphError> {
        let manifests = self.manifests.read().unwrap();
        let mut rows: Vec<SnapshotSummaryRow> = manifests
            .iter()
            .map(|m| SnapshotSummaryRow {
                snapshot_id: m.snapshot_id.clone(),
                discovered_at: m.discovered_at.clone(),
                resources: m.entries.len(),
            })
            .collect();
        rows.reverse(); // newest first
        Ok(rows)
    }

    async fn get_snapshot_resources(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<SnapshotContents>, GraphError> {
        let manifests = self.manifests.read().unwrap();
        let versions = self.versions.read().unwrap();
        let Some(m) = manifests.iter().find(|m| m.snapshot_id == snapshot_id) else {
            return Ok(None);
        };
        let resources = m
            .entries
            .iter()
            .filter_map(|(native_id, vid)| {
                versions
                    .get(vid)
                    .map(|v| v.to_resource(native_id, &m.snapshot_id, &m.discovered_at))
            })
            .collect();
        Ok(Some(SnapshotContents {
            snapshot_id: m.snapshot_id.clone(),
            discovered_at: m.discovered_at.clone(),
            provenance: m.provenance.clone(),
            resources,
            edges: m.edges.clone(),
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

#[async_trait]
impl GraphStore for InMemoryGraphStore {
    async fn upsert_resources(&self, resources: &[CanonicalResource]) -> Result<(), GraphError> {
        let mut nodes = self.nodes.write().unwrap();
        for r in resources {
            nodes.insert(r.native_id.clone(), r.clone());
        }
        Ok(())
    }

    async fn upsert_edges(&self, edges: &[Edge], snapshot_id: &str) -> Result<(), GraphError> {
        let nodes = self.nodes.read().unwrap();
        let mut map = self.edges.write().unwrap();
        for e in edges {
            if nodes.contains_key(&e.from_native_id) && nodes.contains_key(&e.to_native_id) {
                map.insert(e.clone(), snapshot_id.to_string());
            }
        }
        Ok(())
    }

    async fn sweep_stale_edges(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError> {
        let skip: std::collections::HashSet<&str> =
            skip_account_ids.iter().map(String::as_str).collect();
        // Acquire nodes read lock before edges write lock (lock order: nodes → edges).
        let nodes = self.nodes.read().unwrap();
        let mut map = self.edges.write().unwrap();
        let before = map.len();
        map.retain(|edge, snap| {
            if snap == snapshot_id {
                return true; // re-observed this run — keep
            }
            // Keep if either endpoint belongs to a skipped (failed) account.
            let from_account = nodes
                .get(&edge.from_native_id)
                .map(|n| n.account_id.as_str());
            let to_account = nodes.get(&edge.to_native_id).map(|n| n.account_id.as_str());
            from_account.is_some_and(|a| skip.contains(a))
                || to_account.is_some_and(|a| skip.contains(a))
        });
        Ok(before - map.len())
    }

    // Lock order everywhere in this file: nodes → edges → org_nodes → account_edges.
    async fn get_graph(&self) -> Result<GraphSnapshot, GraphError> {
        Ok(GraphSnapshot {
            nodes: self.nodes.read().unwrap().values().cloned().collect(),
            edges: self.edges.read().unwrap().keys().cloned().collect(),
            org_nodes: self.org_nodes.read().unwrap().values().cloned().collect(),
            account_edges: self.account_edges.read().unwrap().keys().cloned().collect(),
        })
    }

    async fn mark_stale_except(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError> {
        let skip: std::collections::HashSet<&str> =
            skip_account_ids.iter().map(String::as_str).collect();
        let mut nodes = self.nodes.write().unwrap();
        let mut count = 0usize;
        for node in nodes.values_mut() {
            if node.snapshot_id != snapshot_id
                && node.state == ResourceState::Active
                && !skip.contains(node.account_id.as_str())
            {
                node.state = ResourceState::Stale;
                count += 1;
            }
        }
        Ok(count)
    }

    async fn upsert_org_tree(&self, nodes: &[OrgNode]) -> Result<(), GraphError> {
        // Org hierarchy lives entirely in org_nodes (parent_native_id);
        // no edges are materialized for it.
        let mut org = self.org_nodes.write().unwrap();
        for node in nodes {
            org.insert(node.native_id.clone(), node.clone());
        }
        Ok(())
    }

    async fn upsert_account_edges(&self, edges: &[Edge]) -> Result<(), GraphError> {
        // Collect valid edges first (read locks in canonical order), then insert.
        let valid: Vec<Edge> = {
            let nodes = self.nodes.read().unwrap();
            let org = self.org_nodes.read().unwrap();
            edges
                .iter()
                .filter(|e| {
                    org.contains_key(&e.from_native_id) && nodes.contains_key(&e.to_native_id)
                })
                .cloned()
                .collect()
        };
        let mut acct_edges = self.account_edges.write().unwrap();
        for e in valid {
            acct_edges.insert(e, ());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        CanonicalResource, CanonicalType, Edge, EdgeType, OrgNode, OrgNodeKind, ResourceState,
    };

    fn resource(id: &str) -> CanonicalResource {
        CanonicalResource {
            canonical_type: CanonicalType::ObjectStorage,
            provider: "aws".into(),
            native_id: id.into(),
            account_id: "123456789012".into(),
            region: "us-east-1".into(),
            name: id.into(),
            properties: serde_json::json!({}),
            snapshot_id: "snap-1".into(),
            state: ResourceState::Active,
            discovered_at: "2026-06-11T00:00:00Z".into(),
        }
    }

    #[tokio::test]
    async fn upsert_is_idempotent_on_native_id() {
        let store = InMemoryGraphStore::default();
        store
            .upsert_resources(&[resource("a"), resource("a")])
            .await
            .unwrap();
        store.upsert_resources(&[resource("a")]).await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.nodes.len(), 1);
    }

    #[tokio::test]
    async fn upsert_overwrites_existing_resource() {
        let store = InMemoryGraphStore::default();
        store.upsert_resources(&[resource("a")]).await.unwrap();
        let mut updated = resource("a");
        updated.name = "renamed".into();
        updated.properties = serde_json::json!({"versioning": true});
        store.upsert_resources(&[updated.clone()]).await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.nodes.len(), 1);
        assert_eq!(g.nodes[0], updated);
    }

    #[tokio::test]
    async fn nodes_are_ordered_by_native_id() {
        let store = InMemoryGraphStore::default();
        store
            .upsert_resources(&[resource("b"), resource("a")])
            .await
            .unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.nodes[0].native_id, "a");
        assert_eq!(g.nodes[1].native_id, "b");
    }

    #[tokio::test]
    async fn dangling_edges_are_dropped() {
        let store = InMemoryGraphStore::default();
        store.upsert_resources(&[resource("a")]).await.unwrap();
        let e = Edge {
            from_native_id: "a".into(),
            to_native_id: "ghost".into(),
            edge_type: EdgeType::Contains,
        };
        store.upsert_edges(&[e], "snap-1").await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.edges.len(), 0);
    }

    #[tokio::test]
    async fn mark_stale_except_flips_old_snapshots() {
        let store = InMemoryGraphStore::default();
        let mut old = resource("old");
        old.snapshot_id = "snap-0".into();
        store
            .upsert_resources(&[old, resource("new")])
            .await
            .unwrap(); // resource() uses snap-1
        let changed = store.mark_stale_except("snap-1", &[]).await.unwrap();
        assert_eq!(changed, 1);
        let g = store.get_graph().await.unwrap();
        let old = g.nodes.iter().find(|n| n.native_id == "old").unwrap();
        let new = g.nodes.iter().find(|n| n.native_id == "new").unwrap();
        assert_eq!(old.state, ResourceState::Stale);
        assert_eq!(new.state, ResourceState::Active);
    }

    #[tokio::test]
    async fn mark_stale_except_protects_skipped_accounts() {
        // Two accounts, each with one old-snapshot resource.
        // Account B's collector failed this run, so it is in the skip list.
        let store = InMemoryGraphStore::default();

        let mut res_a = resource("res-a");
        res_a.account_id = "account-a".into();
        res_a.snapshot_id = "snap-0".into();

        let mut res_b = resource("res-b");
        res_b.account_id = "account-b".into();
        res_b.snapshot_id = "snap-0".into();

        store.upsert_resources(&[res_a, res_b]).await.unwrap();

        let skip = vec!["account-b".to_string()];
        let changed = store.mark_stale_except("snap-1", &skip).await.unwrap();
        assert_eq!(changed, 1, "only account-a's resource should flip");

        let g = store.get_graph().await.unwrap();
        let a = g.nodes.iter().find(|n| n.native_id == "res-a").unwrap();
        let b = g.nodes.iter().find(|n| n.native_id == "res-b").unwrap();
        assert_eq!(
            a.state,
            ResourceState::Stale,
            "account-a resource must be stale (swept)"
        );
        assert_eq!(
            b.state,
            ResourceState::Active,
            "skipped account-b resource must remain active"
        );
    }

    #[tokio::test]
    async fn mark_stale_sweeps_accounts_that_left_the_scope() {
        // A resource from an account no longer in any scope still ages out
        // when it is not in the skip list.
        let store = InMemoryGraphStore::default();
        let mut ghost = resource("ghost-res");
        ghost.account_id = "departed-account".into();
        ghost.snapshot_id = "snap-0".into();
        store.upsert_resources(&[ghost]).await.unwrap();

        let changed = store.mark_stale_except("snap-1", &[]).await.unwrap();
        assert_eq!(changed, 1);
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.nodes[0].state, ResourceState::Stale);
    }

    #[tokio::test]
    async fn edges_round_trip_and_dedupe() {
        let store = InMemoryGraphStore::default();
        store
            .upsert_resources(&[resource("a"), resource("b")])
            .await
            .unwrap();
        let e = Edge {
            from_native_id: "a".into(),
            to_native_id: "b".into(),
            edge_type: EdgeType::Contains,
        };
        store
            .upsert_edges(&[e.clone(), e.clone()], "snap-1")
            .await
            .unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].edge_type, EdgeType::Contains);
    }

    #[tokio::test]
    async fn sweep_removes_edges_from_old_snapshots() {
        let store = InMemoryGraphStore::default();
        store
            .upsert_resources(&[resource("a"), resource("b")])
            .await
            .unwrap();
        let e = Edge {
            from_native_id: "a".into(),
            to_native_id: "b".into(),
            edge_type: EdgeType::ReadsFrom,
        };
        // observed in snap-1
        store
            .upsert_edges(std::slice::from_ref(&e), "snap-1")
            .await
            .unwrap();
        // a later run (snap-2) re-observes nothing; sweep removes the stale edge
        let removed = store.sweep_stale_edges("snap-2", &[]).await.unwrap();
        assert_eq!(removed, 1);
        let g = store.get_graph().await.unwrap();
        assert!(g.edges.is_empty());
    }

    #[tokio::test]
    async fn sweep_keeps_reobserved_and_protected_edges() {
        let store = InMemoryGraphStore::default();
        let mut ra = resource("a");
        ra.account_id = "acct-a".into();
        let mut rb = resource("b");
        rb.account_id = "acct-a".into();
        let mut rc = resource("c");
        rc.account_id = "acct-skip".into();
        let mut rd = resource("d");
        rd.account_id = "acct-skip".into();
        store.upsert_resources(&[ra, rb, rc, rd]).await.unwrap();
        let e_ab = Edge {
            from_native_id: "a".into(),
            to_native_id: "b".into(),
            edge_type: EdgeType::ReadsFrom,
        };
        let e_cd = Edge {
            from_native_id: "c".into(),
            to_native_id: "d".into(),
            edge_type: EdgeType::ReadsFrom,
        };
        store
            .upsert_edges(&[e_ab.clone(), e_cd.clone()], "snap-1")
            .await
            .unwrap();
        // snap-2 re-observes a->b only
        store
            .upsert_edges(std::slice::from_ref(&e_ab), "snap-2")
            .await
            .unwrap();
        // sweep for snap-2, skipping acct-skip: a->b kept (re-observed), c->d kept (protected account)
        let removed = store
            .sweep_stale_edges("snap-2", &["acct-skip".to_string()])
            .await
            .unwrap();
        assert_eq!(removed, 0);
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.edges.len(), 2);
    }

    fn org_node(kind: OrgNodeKind, id: &str, parent: Option<&str>) -> OrgNode {
        OrgNode {
            kind,
            native_id: id.into(),
            name: id.into(),
            parent_native_id: parent.map(str::to_owned),
        }
    }

    #[tokio::test]
    async fn upsert_org_tree_is_idempotent() {
        let store = InMemoryGraphStore::default();
        let nodes = vec![
            org_node(OrgNodeKind::Organization, "o-root", None),
            org_node(OrgNodeKind::CloudAccount, "111111111111", Some("o-root")),
        ];
        store.upsert_org_tree(&nodes).await.unwrap();
        store.upsert_org_tree(&nodes).await.unwrap(); // second call must not duplicate
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.org_nodes.len(), 2);
    }

    #[tokio::test]
    async fn org_hierarchy_is_not_materialized_as_edges() {
        let store = InMemoryGraphStore::default();
        let nodes = vec![
            org_node(OrgNodeKind::Organization, "o-root", None),
            org_node(OrgNodeKind::CloudAccount, "111111111111", Some("o-root")),
        ];
        store.upsert_org_tree(&nodes).await.unwrap();
        let g = store.get_graph().await.unwrap();
        // The hierarchy is carried by parent_native_id, not by edges.
        assert!(g.edges.is_empty());
        let acct = g
            .org_nodes
            .iter()
            .find(|n| n.native_id == "111111111111")
            .unwrap();
        assert_eq!(acct.parent_native_id.as_deref(), Some("o-root"));
    }

    #[tokio::test]
    async fn get_graph_includes_org_nodes() {
        let store = InMemoryGraphStore::default();
        let nodes = vec![org_node(OrgNodeKind::CloudAccount, "111111111111", None)];
        store.upsert_org_tree(&nodes).await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert_eq!(g.org_nodes.len(), 1);
        assert_eq!(g.org_nodes[0].kind, OrgNodeKind::CloudAccount);
        assert_eq!(g.org_nodes[0].native_id, "111111111111");
    }

    #[tokio::test]
    async fn upsert_account_edges_links_account_to_resource() {
        let store = InMemoryGraphStore::default();
        // Set up: org node (CloudAccount) + a resource.
        store
            .upsert_org_tree(&[org_node(OrgNodeKind::CloudAccount, "111111111111", None)])
            .await
            .unwrap();
        store.upsert_resources(&[resource("res-1")]).await.unwrap();

        let acct_edge = Edge {
            from_native_id: "111111111111".into(),
            to_native_id: "res-1".into(),
            edge_type: EdgeType::Contains,
        };
        store.upsert_account_edges(&[acct_edge]).await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert!(
            g.edges.is_empty(),
            "account edges must not appear in resource edges"
        );
        let found = g.account_edges.iter().any(|e| {
            e.from_native_id == "111111111111"
                && e.to_native_id == "res-1"
                && e.edge_type == EdgeType::Contains
        });
        assert!(found, "account→resource CONTAINS edge in account_edges");
    }

    #[tokio::test]
    async fn upsert_account_edges_drops_unknown_resource() {
        let store = InMemoryGraphStore::default();
        store
            .upsert_org_tree(&[org_node(OrgNodeKind::CloudAccount, "111111111111", None)])
            .await
            .unwrap();
        // No resource upserted — edge should be dropped.
        let acct_edge = Edge {
            from_native_id: "111111111111".into(),
            to_native_id: "ghost-resource".into(),
            edge_type: EdgeType::Contains,
        };
        store.upsert_account_edges(&[acct_edge]).await.unwrap();
        let g = store.get_graph().await.unwrap();
        assert!(
            g.account_edges.is_empty(),
            "dangling account edge should be dropped"
        );
    }
}
