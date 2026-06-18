use parallax::graph::archive::{ArchivedSnapshot, Provenance, SnapshotArchive};
use parallax::graph::memory::InMemoryGraphStore;
use parallax::model::*;

fn res(native_id: &str, name: &str, props: serde_json::Value) -> CanonicalResource {
    CanonicalResource {
        canonical_type: CanonicalType::ObjectStorage,
        provider: "aws".into(),
        native_id: native_id.into(),
        account_id: "a1".into(),
        region: "us-east-1".into(),
        name: name.into(),
        properties: props,
        snapshot_id: "x".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    }
}

fn snap(
    id: &str,
    ts: &str,
    resources: Vec<CanonicalResource>,
    edges: Vec<Edge>,
) -> ArchivedSnapshot {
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
}

#[tokio::test]
async fn write_list_resources_and_diff_round_trip() {
    let store = InMemoryGraphStore::default();
    store
        .write_snapshot(
            snap(
                "s1",
                "2026-06-10T00:00:00Z",
                vec![
                    res("a", "a", serde_json::json!({"v": 1})),
                    res("b", "b", serde_json::json!({})),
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
            snap(
                "s2",
                "2026-06-14T00:00:00Z",
                vec![
                    res("a", "a", serde_json::json!({"v": 2})),
                    res("c", "c", serde_json::json!({})),
                ],
                vec![],
            ),
            10,
        )
        .await
        .unwrap();

    // list — newest first
    let list = store.list_snapshots().await.unwrap();
    assert_eq!(
        list.iter()
            .map(|s| s.snapshot_id.as_str())
            .collect::<Vec<_>>(),
        ["s2", "s1"]
    );
    assert_eq!(list[0].resources, 2);

    // resources of s1
    let c = store.get_snapshot_resources("s1").await.unwrap().unwrap();
    assert_eq!(c.resources.len(), 2);
    assert_eq!(c.edges.len(), 1);
    assert!(c
        .resources
        .iter()
        .any(|r| r.native_id == "a" && r.properties == serde_json::json!({"v": 1})));

    // diff s1 -> s2
    let d = store.diff("s1", "s2").await.unwrap().unwrap();
    assert_eq!(
        d.added
            .iter()
            .map(|r| r.native_id.as_str())
            .collect::<Vec<_>>(),
        ["c"]
    );
    assert_eq!(
        d.removed
            .iter()
            .map(|r| r.native_id.as_str())
            .collect::<Vec<_>>(),
        ["b"]
    );
    assert_eq!(d.changed.len(), 1);
    assert_eq!(d.changed[0].native_id, "a");
    assert_eq!(d.edges.removed.len(), 1);
}

#[tokio::test]
async fn dedup_shares_unchanged_versions() {
    let store = InMemoryGraphStore::default();
    let unchanged = || res("a", "a", serde_json::json!({"v": 1}));
    store
        .write_snapshot(snap("s1", "t1", vec![unchanged()], vec![]), 10)
        .await
        .unwrap();
    store
        .write_snapshot(snap("s2", "t2", vec![unchanged()], vec![]), 10)
        .await
        .unwrap();
    // both snapshots resolve, sharing one underlying version
    assert_eq!(store.version_count(), 1);
}

#[tokio::test]
async fn retention_prunes_oldest_and_gcs_orphans() {
    let store = InMemoryGraphStore::default();
    // cap = 2; three snapshots, the oldest's unique resource must be GC'd
    store
        .write_snapshot(
            snap(
                "s1",
                "t1",
                vec![res("only_in_s1", "x", serde_json::json!({}))],
                vec![],
            ),
            2,
        )
        .await
        .unwrap();
    store
        .write_snapshot(
            snap(
                "s2",
                "t2",
                vec![res("k", "k", serde_json::json!({}))],
                vec![],
            ),
            2,
        )
        .await
        .unwrap();
    let pruned = store
        .write_snapshot(
            snap(
                "s3",
                "t3",
                vec![res("k", "k", serde_json::json!({}))],
                vec![],
            ),
            2,
        )
        .await
        .unwrap();
    assert_eq!(pruned, 1);
    let ids: Vec<String> = store
        .list_snapshots()
        .await
        .unwrap()
        .into_iter()
        .map(|s| s.snapshot_id)
        .collect();
    assert_eq!(ids, ["s3", "s2"]); // s1 pruned
    assert!(store.get_snapshot_resources("s1").await.unwrap().is_none());
    // s1's unique version is gone; s2/s3 share "k" so that version remains
    assert_eq!(store.version_count(), 1);
    assert!(store.diff("s1", "s2").await.unwrap().is_none()); // unknown id
}
