use std::sync::Arc;

use parallax::graph::neo4j::Neo4jGraphStore;
use parallax::graph::GraphStore;
use parallax::model::*;
use testcontainers_modules::neo4j::Neo4j;
use testcontainers_modules::testcontainers::runners::AsyncRunner;

fn resource(id: &str, ct: CanonicalType) -> CanonicalResource {
    CanonicalResource {
        canonical_type: ct,
        provider: "aws".into(),
        native_id: id.into(),
        account_id: "123456789012".into(),
        region: "us-east-1".into(),
        name: id.into(),
        properties: serde_json::json!({"k": "v", "nested": {"deep": [1, 2]}}),
        snapshot_id: "snap-1".into(),
        state: ResourceState::Active,
        discovered_at: "2026-06-11T00:00:00Z".into(),
    }
}

#[tokio::test]
async fn neo4j_round_trip_idempotent_upsert_and_edges() {
    let container = Neo4j::default()
        .start()
        .await
        .expect("start neo4j container");
    let port = container.image().bolt_port_ipv4().unwrap();
    let uri = format!("bolt://127.0.0.1:{port}");
    // Neo4j testcontainers-modules defaults: user "neo4j", password "password"
    let user = container.image().user().unwrap_or("neo4j").to_string();
    let pass = container
        .image()
        .password()
        .unwrap_or("password")
        .to_string();

    let store: Arc<dyn GraphStore> =
        Arc::new(Neo4jGraphStore::connect(&uri, &user, &pass).await.unwrap());

    // idempotent node upsert + overwrite semantics
    let a = resource("arn:vpc:main", CanonicalType::VirtualNetwork);
    let mut b = resource("arn:db:orders", CanonicalType::RelationalDb);
    store
        .upsert_resources(&[a.clone(), b.clone()])
        .await
        .unwrap();
    b.name = "orders-renamed".into();
    store.upsert_resources(&[b.clone()]).await.unwrap();

    // idempotent edge upsert
    let e = Edge {
        from_native_id: "arn:vpc:main".into(),
        to_native_id: "arn:db:orders".into(),
        edge_type: EdgeType::Contains,
    };
    store
        .upsert_edges(std::slice::from_ref(&e), "snap-1")
        .await
        .unwrap();
    store
        .upsert_edges(std::slice::from_ref(&e), "snap-1")
        .await
        .unwrap();

    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 2);
    assert_eq!(g.edges.len(), 1);

    // Full-struct equality: b is the last-upserted version
    let db = g
        .nodes
        .iter()
        .find(|n| n.native_id == "arn:db:orders")
        .unwrap();
    assert_eq!(*db, b);

    // Edge endpoints
    assert_eq!(g.edges[0].from_native_id, "arn:vpc:main");
    assert_eq!(g.edges[0].to_native_id, "arn:db:orders");
    assert_eq!(g.edges[0].edge_type, EdgeType::Contains);

    // Dangling edge is silently dropped (endpoint does not exist)
    let dangling = Edge {
        from_native_id: "arn:vpc:main".into(),
        to_native_id: "arn:ghost".into(),
        edge_type: EdgeType::Contains,
    };
    store.upsert_edges(&[dangling], "snap-1").await.unwrap();
    let g2 = store.get_graph().await.unwrap();
    assert_eq!(g2.edges.len(), 1, "dangling edge must be dropped");

    // Re-upsert arn:db:orders with a different canonical_type; verify round-trip
    let mut b_nosql = b.clone();
    b_nosql.canonical_type = CanonicalType::NoSqlDb;
    store.upsert_resources(&[b_nosql.clone()]).await.unwrap();
    let g3 = store.get_graph().await.unwrap();
    let db3 = g3
        .nodes
        .iter()
        .find(|n| n.native_id == "arn:db:orders")
        .unwrap();
    assert_eq!(
        db3.canonical_type,
        CanonicalType::NoSqlDb,
        "canonical_type must be updated to NoSqlDb"
    );
    // Verify via full-struct equality that the rest of the node is intact
    assert_eq!(*db3, b_nosql);

    // batch upsert: 250 resources in one call round-trips completely
    let many: Vec<CanonicalResource> = (0..250)
        .map(|i| resource(&format!("arn:bulk:{i:04}"), CanonicalType::ObjectStorage))
        .collect();
    store.upsert_resources(&many).await.unwrap();
    let g4 = store.get_graph().await.unwrap();
    assert_eq!(g4.nodes.len(), 252); // 2 from earlier + 250 bulk

    // mark_stale_except: upsert one snap-2 resource; everything else (snap-1) becomes stale
    let mut snap2_res = resource("arn:snap2:only", CanonicalType::ObjectStorage);
    snap2_res.snapshot_id = "snap-2".into();
    store.upsert_resources(&[snap2_res]).await.unwrap();
    // Empty skip list: nothing is protected, the full sweep applies.
    let stale_count = store.mark_stale_except("snap-2", &[]).await.unwrap();
    // All 252 snap-1 nodes should be marked stale; snap-2 node stays active
    assert_eq!(
        stale_count, 252,
        "all snap-1 nodes should be transitioned to stale"
    );
    let g5 = store.get_graph().await.unwrap();
    let snap2_node = g5
        .nodes
        .iter()
        .find(|n| n.native_id == "arn:snap2:only")
        .unwrap();
    assert_eq!(
        snap2_node.state,
        ResourceState::Active,
        "snap-2 node must stay active"
    );
    for n in g5.nodes.iter().filter(|n| n.snapshot_id == "snap-1") {
        assert_eq!(
            n.state,
            ResourceState::Stale,
            "snap-1 node {} must be stale",
            n.native_id
        );
    }

    // --- edge sweep: re-observed edge survives; never-reobserved edge is removed ---
    // Set up two fresh resources for sweep testing.
    let x = resource("arn:sweep:x", CanonicalType::ObjectStorage);
    let y = resource("arn:sweep:y", CanonicalType::ObjectStorage);
    let z = resource("arn:sweep:z", CanonicalType::ObjectStorage);
    store.upsert_resources(&[x, y, z]).await.unwrap();

    let e_xy = Edge {
        from_native_id: "arn:sweep:x".into(),
        to_native_id: "arn:sweep:y".into(),
        edge_type: EdgeType::ReadsFrom,
    };
    let e_xz = Edge {
        from_native_id: "arn:sweep:x".into(),
        to_native_id: "arn:sweep:z".into(),
        edge_type: EdgeType::ReadsFrom,
    };
    // Both edges observed in snap-1.
    store
        .upsert_edges(&[e_xy.clone(), e_xz.clone()], "snap-1")
        .await
        .unwrap();

    // snap-2 re-observes x→y and the original e (vpc→db) so they survive the sweep.
    // Only x→z is left stamped snap-1 (never-reobserved).
    store
        .upsert_edges(&[e_xy.clone(), e.clone()], "snap-2")
        .await
        .unwrap();

    // sweep for snap-2 with no skip: x→z (stale) should be removed, x→y and e kept.
    let swept = store.sweep_stale_edges("snap-2", &[]).await.unwrap();
    assert_eq!(swept, 1, "one stale edge (x→z) should be removed");

    // Verify only x→y remains in the graph.
    let g_sweep = store.get_graph().await.unwrap();
    let sweep_edges: Vec<&Edge> = g_sweep
        .edges
        .iter()
        .filter(|edge| {
            edge.from_native_id.starts_with("arn:sweep:")
                || edge.to_native_id.starts_with("arn:sweep:")
        })
        .collect();
    assert_eq!(
        sweep_edges.len(),
        1,
        "only the re-observed edge should remain"
    );
    assert_eq!(sweep_edges[0].from_native_id, "arn:sweep:x");
    assert_eq!(sweep_edges[0].to_native_id, "arn:sweep:y");
}

#[tokio::test]
async fn neo4j_org_tree_upsert_idempotent_and_parent_edge() {
    let container = Neo4j::default()
        .start()
        .await
        .expect("start neo4j container");
    let port = container.image().bolt_port_ipv4().unwrap();
    let uri = format!("bolt://127.0.0.1:{port}");
    let user = container.image().user().unwrap_or("neo4j").to_string();
    let pass = container
        .image()
        .password()
        .unwrap_or("password")
        .to_string();

    let store: Arc<dyn GraphStore> =
        Arc::new(Neo4jGraphStore::connect(&uri, &user, &pass).await.unwrap());

    let org = OrgNode {
        kind: OrgNodeKind::Organization,
        native_id: "o-root".into(),
        name: "my-org".into(),
        parent_native_id: None,
    };
    let acct = OrgNode {
        kind: OrgNodeKind::CloudAccount,
        native_id: "111111111111".into(),
        name: "prod".into(),
        parent_native_id: Some("o-root".into()),
    };

    // Idempotency: calling twice must not duplicate nodes.
    store
        .upsert_org_tree(&[org.clone(), acct.clone()])
        .await
        .unwrap();
    store
        .upsert_org_tree(&[org.clone(), acct.clone()])
        .await
        .unwrap();

    let g = store.get_graph().await.unwrap();
    assert_eq!(g.org_nodes.len(), 2, "exactly 2 org nodes after 2 upserts");

    // Org nodes are NOT :Resource, so resource list stays empty.
    assert!(
        g.nodes.is_empty(),
        "org nodes must not appear in resource list"
    );

    // org_nodes in snapshot include both.
    let found_org = g.org_nodes.iter().any(|n| n.native_id == "o-root");
    let found_acct = g.org_nodes.iter().any(|n| n.native_id == "111111111111");
    assert!(found_org, "organization node must be in snapshot");
    assert!(found_acct, "cloud account node must be in snapshot");
}

#[tokio::test]
async fn neo4j_upsert_account_edges() {
    let container = Neo4j::default()
        .start()
        .await
        .expect("start neo4j container");
    let port = container.image().bolt_port_ipv4().unwrap();
    let uri = format!("bolt://127.0.0.1:{port}");
    let user = container.image().user().unwrap_or("neo4j").to_string();
    let pass = container
        .image()
        .password()
        .unwrap_or("password")
        .to_string();

    let store: Arc<dyn GraphStore> =
        Arc::new(Neo4jGraphStore::connect(&uri, &user, &pass).await.unwrap());

    // Set up: one CloudAccount org node + one resource.
    let acct = OrgNode {
        kind: OrgNodeKind::CloudAccount,
        native_id: "111111111111".into(),
        name: "prod".into(),
        parent_native_id: None,
    };
    store.upsert_org_tree(&[acct]).await.unwrap();
    store
        .upsert_resources(&[resource("arn:vpc:main", CanonicalType::VirtualNetwork)])
        .await
        .unwrap();

    let edge = Edge {
        from_native_id: "111111111111".into(),
        to_native_id: "arn:vpc:main".into(),
        edge_type: EdgeType::Contains,
    };
    // Idempotent.
    store
        .upsert_account_edges(std::slice::from_ref(&edge))
        .await
        .unwrap();
    store.upsert_account_edges(&[edge]).await.unwrap();

    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 1);
    // Account containment is reported in account_edges, never in edges.
    assert!(g.edges.is_empty());
    assert_eq!(g.account_edges.len(), 1);
    assert_eq!(g.account_edges[0].from_native_id, "111111111111");
    assert_eq!(g.account_edges[0].to_native_id, "arn:vpc:main");
}

#[tokio::test]
async fn unknown_relationship_types_are_skipped() {
    let container = Neo4j::default()
        .start()
        .await
        .expect("start neo4j container");
    let port = container.image().bolt_port_ipv4().unwrap();
    let uri = format!("bolt://127.0.0.1:{port}");
    let user = container.image().user().unwrap_or("neo4j").to_string();
    let pass = container
        .image()
        .password()
        .unwrap_or("password")
        .to_string();
    let store = Neo4jGraphStore::connect(&uri, &user, &pass).await.unwrap();

    store
        .upsert_resources(&[
            resource("a", CanonicalType::ObjectStorage),
            resource("b", CanonicalType::ObjectStorage),
        ])
        .await
        .unwrap();
    // create a non-canonical relationship directly
    store
        .run_raw("MATCH (a:Resource {native_id:'a'}), (b:Resource {native_id:'b'}) MERGE (a)-[:LEGACY_LINK]->(b)")
        .await
        .unwrap();

    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 2);
    assert!(g.edges.is_empty()); // LEGACY_LINK skipped with a warning, not a 500
}

#[tokio::test]
async fn neo4j_snapshot_archive_round_trip() {
    use parallax::graph::archive::{ArchivedSnapshot, Provenance, SnapshotArchive};
    let container = Neo4j::default()
        .start()
        .await
        .expect("start neo4j container");
    let port = container.image().bolt_port_ipv4().unwrap();
    let uri = format!("bolt://127.0.0.1:{port}");
    let user = container.image().user().unwrap_or("neo4j").to_string();
    let pass = container
        .image()
        .password()
        .unwrap_or("password")
        .to_string();
    let store = Neo4jGraphStore::connect(&uri, &user, &pass).await.unwrap();

    let r = |nid: &str, props: serde_json::Value| CanonicalResource {
        canonical_type: CanonicalType::ObjectStorage,
        provider: "aws".into(),
        native_id: nid.into(),
        account_id: "a1".into(),
        region: "us-east-1".into(),
        name: nid.into(),
        properties: props,
        snapshot_id: "x".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    };
    let mk = |id: &str, ts: &str, resources: Vec<CanonicalResource>, edges: Vec<Edge>| {
        ArchivedSnapshot {
            snapshot_id: id.into(),
            discovered_at: ts.into(),
            provenance: Provenance {
                covered_account_ids: vec!["a1".into()],
                skipped_account_ids: vec![],
            },
            resources,
            edges,
        }
    };

    store
        .write_snapshot(
            mk(
                "s1",
                "2026-06-10T00:00:00Z",
                vec![
                    r("a", serde_json::json!({"v": 1})),
                    r("b", serde_json::json!({})),
                ],
                vec![Edge {
                    from_native_id: "a".into(),
                    to_native_id: "b".into(),
                    edge_type: EdgeType::ReadsFrom,
                }],
            ),
            10,
        )
        .await
        .unwrap();
    store
        .write_snapshot(
            mk(
                "s2",
                "2026-06-14T00:00:00Z",
                vec![
                    r("a", serde_json::json!({"v": 2})),
                    r("c", serde_json::json!({})),
                ],
                vec![],
            ),
            10,
        )
        .await
        .unwrap();

    let list = store.list_snapshots().await.unwrap();
    assert_eq!(
        list.iter()
            .map(|s| s.snapshot_id.as_str())
            .collect::<Vec<_>>(),
        ["s2", "s1"]
    );

    let c = store.get_snapshot_resources("s1").await.unwrap().unwrap();
    assert_eq!(c.resources.len(), 2);
    assert_eq!(c.edges.len(), 1);

    let d = store.diff("s1", "s2").await.unwrap().unwrap();
    assert_eq!(
        d.added
            .iter()
            .map(|x| x.native_id.as_str())
            .collect::<Vec<_>>(),
        ["c"]
    );
    assert_eq!(
        d.removed
            .iter()
            .map(|x| x.native_id.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
    assert_eq!(d.changed.len(), 1);

    // retention: a third snapshot at cap=2 prunes s1
    let pruned = store
        .write_snapshot(
            mk(
                "s3",
                "2026-06-15T00:00:00Z",
                vec![r("a", serde_json::json!({"v": 2}))],
                vec![],
            ),
            2,
        )
        .await
        .unwrap();
    assert_eq!(pruned, 1);
    assert!(store.get_snapshot_resources("s1").await.unwrap().is_none());
}
