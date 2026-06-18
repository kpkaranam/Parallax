use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use parallax::api::{app, app_with_timeout};
use parallax::graph::archive::{ArchivedSnapshot, Provenance, SnapshotArchive};
use parallax::graph::memory::InMemoryGraphStore;
use parallax::graph::{GraphError, GraphStore};
use parallax::model::*;
use std::sync::Arc;
use std::time::Duration;

fn aws_only_providers(
    collectors_factory: parallax::api::CollectorFactory,
    resolver: Option<Arc<dyn parallax::scope::ScopeResolver>>,
) -> parallax::api::ProviderRegistry {
    let mut m = std::collections::HashMap::new();
    m.insert(
        "aws".to_string(),
        parallax::api::ProviderEntry {
            provider: Arc::new(parallax::discovery::providers::aws::AwsProvider::new(
                collectors_factory(),
            )),
            scope_resolver: resolver,
        },
    );
    m
}

// Satisfy the new GraphStore trait methods on HangingStore.
// These methods are not exercised by the timeout test; they just need to compile.

#[tokio::test]
async fn health_returns_ok() {
    let router = app(Arc::new(InMemoryGraphStore::default()));
    let res = router
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(json["status"], "ok");
}

#[tokio::test]
async fn api_graph_returns_nodes_and_edges() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[CanonicalResource {
            canonical_type: CanonicalType::RelationalDb,
            provider: "aws".into(),
            native_id: "arn:db:orders".into(),
            account_id: "123456789012".into(),
            region: "us-east-1".into(),
            name: "orders".into(),
            properties: serde_json::json!({"engine": "postgres"}),
            snapshot_id: "snap-1".into(),
            state: ResourceState::Active,
            discovered_at: "2026-06-11T00:00:00Z".into(),
        }])
        .await
        .unwrap();

    let res = app(store)
        .oneshot(
            Request::builder()
                .uri("/api/graph")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    let g: GraphSnapshot = serde_json::from_slice(&body).unwrap();
    assert_eq!(g.nodes.len(), 1);
    assert_eq!(g.nodes[0].native_id, "arn:db:orders");
    assert!(g.edges.is_empty());
}

/// A store whose queries never complete, simulating an unreachable backend.
struct HangingStore;

#[async_trait::async_trait]
impl GraphStore for HangingStore {
    async fn upsert_resources(&self, _: &[CanonicalResource]) -> Result<(), GraphError> {
        std::future::pending().await
    }
    async fn upsert_edges(&self, _: &[Edge], _: &str) -> Result<(), GraphError> {
        std::future::pending().await
    }
    async fn sweep_stale_edges(&self, _: &str, _: &[String]) -> Result<usize, GraphError> {
        std::future::pending().await
    }
    async fn get_graph(&self) -> Result<GraphSnapshot, GraphError> {
        std::future::pending().await
    }
    async fn mark_stale_except(&self, _: &str, _: &[String]) -> Result<usize, GraphError> {
        std::future::pending().await
    }
    async fn upsert_org_tree(&self, _: &[OrgNode]) -> Result<(), GraphError> {
        std::future::pending().await
    }
    async fn upsert_account_edges(&self, _: &[Edge]) -> Result<(), GraphError> {
        std::future::pending().await
    }
}

#[tokio::test]
async fn api_graph_returns_503_when_backend_unresponsive() {
    let router = app_with_timeout(Arc::new(HangingStore), Duration::from_millis(50));
    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/graph")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn discover_endpoint_runs_and_reports() {
    let store = Arc::new(InMemoryGraphStore::default());

    struct OneShot;

    #[async_trait::async_trait]
    impl parallax::discovery::Collector for OneShot {
        fn name(&self) -> &'static str {
            "stub"
        }
        async fn collect(
            &self,
            _c: &parallax::discovery::AwsClients,
            account: &parallax::scope::AccountTarget,
            region: &str,
        ) -> Result<parallax::discovery::CollectorOutput, parallax::discovery::CollectorError>
        {
            Ok(parallax::discovery::CollectorOutput {
                resources: vec![CanonicalResource {
                    canonical_type: CanonicalType::ObjectStorage,
                    provider: "aws".into(),
                    native_id: format!("arn:stub:{}", account.account_id),
                    account_id: account.account_id.clone(),
                    region: region.into(),
                    name: "stub".into(),
                    properties: serde_json::json!({}),
                    snapshot_id: String::new(),
                    state: ResourceState::Active,
                    discovered_at: String::new(),
                }],
                edges: vec![],
            })
        }
    }

    let router = parallax::api::app_with_options(parallax::api::ApiOptions {
        store: store.clone(),
        backend_timeout: Duration::from_secs(5),
        providers: aws_only_providers(Arc::new(|| vec![Box::new(OneShot)]), None),
        floci_endpoint: "http://localhost:4566".into(),
        archive: None,
    });

    // trigger discovery for an explicit account list (no resolver)
    let body = serde_json::json!({
        "accounts": [{
            "account_id": "111111111111",
            "name": "test",
            "org_path": "/root",
            "credential_strategy": {"kind": "ambient"}
        }],
        "region": "us-east-1"
    });
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/discover")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    let body_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    let run_id = v["run_id"].as_str().unwrap().to_string();

    // poll status until completed (bounded)
    let mut status = serde_json::Value::Null;
    for _ in 0..50 {
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/discoveries/{run_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let b = res.into_body().collect().await.unwrap().to_bytes();
        status = serde_json::from_slice(&b).unwrap();
        if status["state"] == "completed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(status["state"], "completed");
    assert!(status["report"]["snapshot_id"].is_string());

    // resource landed in the graph
    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 1);

    // snapshots listing
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/snapshots")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn discovery_status_404_for_unknown_run() {
    let store = Arc::new(InMemoryGraphStore::default());
    let router = app(store);
    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/discoveries/nope")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn simulate_endpoint_returns_blast_radius() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[
            CanonicalResource {
                canonical_type: CanonicalType::RelationalDb,
                provider: "aws".into(),
                native_id: "db".into(),
                account_id: "acct".into(),
                region: "us-east-1".into(),
                name: "db".into(),
                properties: serde_json::json!({}),
                snapshot_id: "s".into(),
                state: ResourceState::Active,
                discovered_at: "t".into(),
            },
            CanonicalResource {
                canonical_type: CanonicalType::ServerlessFunction,
                provider: "aws".into(),
                native_id: "api".into(),
                account_id: "acct".into(),
                region: "us-east-1".into(),
                name: "api".into(),
                properties: serde_json::json!({}),
                snapshot_id: "s".into(),
                state: ResourceState::Active,
                discovered_at: "t".into(),
            },
        ])
        .await
        .unwrap();
    store
        .upsert_edges(
            &[Edge {
                from_native_id: "api".into(),
                to_native_id: "db".into(),
                edge_type: EdgeType::ReadsFrom,
            }],
            "s",
        )
        .await
        .unwrap();

    let router = app(store);
    let body = serde_json::json!({"kind": "node", "native_id": "db"});
    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/simulate")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["simulation"], "blast_radius");
    assert_eq!(v["seed_count"], 1);
    let ids: Vec<&str> = v["impacted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["native_id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"db"));
    assert!(ids.contains(&"api"));
}

#[tokio::test]
async fn snapshots_are_ordered_newest_first_with_timestamp() {
    let store = Arc::new(InMemoryGraphStore::default());
    let mk = |native_id: &str, snap: &str, ts: &str| CanonicalResource {
        canonical_type: CanonicalType::ObjectStorage,
        provider: "aws".into(),
        native_id: native_id.into(),
        account_id: "a".into(),
        region: "us-east-1".into(),
        name: native_id.into(),
        properties: serde_json::json!({}),
        snapshot_id: snap.into(),
        state: ResourceState::Active,
        discovered_at: ts.into(),
    };
    store
        .upsert_resources(&[
            mk("a", "snap-old", "2026-06-10T00:00:00+00:00"),
            mk("b", "snap-old", "2026-06-10T00:00:00+00:00"),
            mk("c", "snap-new", "2026-06-14T00:00:00+00:00"),
        ])
        .await
        .unwrap();

    let res = app(store)
        .oneshot(
            Request::builder()
                .uri("/api/snapshots")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let snaps = v["snapshots"].as_array().unwrap();
    assert_eq!(snaps.len(), 2);
    assert_eq!(snaps[0]["snapshot_id"], "snap-new");
    assert_eq!(snaps[0]["discovered_at"], "2026-06-14T00:00:00+00:00");
    assert_eq!(snaps[0]["resources"], 1);
    assert_eq!(snaps[1]["snapshot_id"], "snap-old");
    assert_eq!(snaps[1]["resources"], 2);
}

#[tokio::test]
async fn simulate_unknown_node_returns_empty_blast_radius() {
    let store = Arc::new(InMemoryGraphStore::default());
    let router = app(store);
    let body = serde_json::json!({"kind": "node", "native_id": "ghost"});
    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/simulate")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["seed_count"], 0);
    assert!(v["impacted"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn materialize_dry_run_returns_plan_without_emulator() {
    let store = Arc::new(InMemoryGraphStore::default());
    // seed a couple resources into the graph to materialize
    store
        .upsert_resources(&[
            CanonicalResource {
                canonical_type: CanonicalType::ObjectStorage,
                provider: "aws".into(),
                native_id: "arn:aws:s3:::b".into(),
                account_id: "a".into(),
                region: "us-east-1".into(),
                name: "b".into(),
                properties: serde_json::json!({}),
                snapshot_id: "s".into(),
                state: ResourceState::Active,
                discovered_at: "t".into(),
            },
            CanonicalResource {
                canonical_type: CanonicalType::ServerlessFunction,
                provider: "aws".into(),
                native_id: "fn".into(),
                account_id: "a".into(),
                region: "us-east-1".into(),
                name: "fn".into(),
                properties: serde_json::json!({}),
                snapshot_id: "s".into(),
                state: ResourceState::Active,
                discovered_at: "t".into(),
            },
        ])
        .await
        .unwrap();

    let router = app(store);
    // dry_run defaults true: returns the plan, never touches an emulator
    let body = serde_json::json!({"dry_run": true});
    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/materialize")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: serde_json::Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["counts"]["mapped"], 1); // bucket
    assert_eq!(v["counts"]["stubbed"], 1); // function
    assert!(v["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|o| o["status"] == "planned"));
}

#[tokio::test]
async fn emulator_status_reports_capability_matrix() {
    let store = Arc::new(InMemoryGraphStore::default());
    let router = app(store);
    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/emulator/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: serde_json::Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(v["endpoint"].is_string());
    // capability matrix lists object_storage as full
    assert_eq!(v["support"]["object_storage"], "full");
    assert_eq!(v["support"]["serverless_function"], "unsupported");
}

#[tokio::test]
async fn snapshot_resources_and_diff_endpoints() {
    let store = Arc::new(InMemoryGraphStore::default());
    let r = |nid: &str, v: i64| CanonicalResource {
        canonical_type: CanonicalType::ObjectStorage,
        provider: "aws".into(),
        native_id: nid.into(),
        account_id: "a1".into(),
        region: "us-east-1".into(),
        name: nid.into(),
        properties: serde_json::json!({"v": v}),
        snapshot_id: "x".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    };
    let prov = Provenance {
        covered_account_ids: vec!["a1".into()],
        skipped_account_ids: vec![],
    };
    store
        .write_snapshot(
            ArchivedSnapshot {
                snapshot_id: "s1".into(),
                discovered_at: "2026-06-10T00:00:00Z".into(),
                provenance: prov.clone(),
                resources: vec![r("a", 1), r("b", 1)],
                edges: vec![],
            },
            10,
        )
        .await
        .unwrap();
    store
        .write_snapshot(
            ArchivedSnapshot {
                snapshot_id: "s2".into(),
                discovered_at: "2026-06-14T00:00:00Z".into(),
                provenance: prov.clone(),
                resources: vec![r("a", 2), r("c", 1)],
                edges: vec![],
            },
            10,
        )
        .await
        .unwrap();

    let router = parallax::api::app_with_options(parallax::api::ApiOptions {
        store: store.clone(),
        backend_timeout: Duration::from_secs(5),
        providers: aws_only_providers(
            Arc::new(parallax::discovery::collectors::default_collectors),
            None,
        ),
        floci_endpoint: "http://localhost:4566".into(),
        archive: Some(store.clone()),
    });

    // resources of s1
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/snapshots/s1/resources")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: serde_json::Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["resources"].as_array().unwrap().len(), 2);

    // diff s1 -> s2
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/snapshots/diff?from=s1&to=s2")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let v: serde_json::Value =
        serde_json::from_slice(&res.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["added"][0]["native_id"], "c");
    assert_eq!(v["removed"][0]["native_id"], "b");
    assert_eq!(v["changed"][0]["native_id"], "a");

    // unknown snapshot -> 404
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/snapshots/nope/resources")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // missing query param -> 400
    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/snapshots/diff?from=s1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn snapshot_diff_without_archive_returns_501() {
    let store = Arc::new(InMemoryGraphStore::default());
    let router = app(store); // app() configures no archive
    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/snapshots/diff?from=a&to=b")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_IMPLEMENTED);
}

#[tokio::test]
async fn discover_rejects_unknown_provider() {
    let store = Arc::new(InMemoryGraphStore::default());
    let router = parallax::api::app_with_options(parallax::api::ApiOptions {
        store: store.clone(),
        backend_timeout: Duration::from_secs(5),
        providers: aws_only_providers(
            Arc::new(parallax::discovery::collectors::default_collectors),
            None,
        ),
        floci_endpoint: "http://localhost:4566".into(),
        archive: None,
    });
    let body = serde_json::json!({ "provider": "azure", "accounts": [], "region": "us-east-1" });
    let res = router
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/discover")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}
