use axum::body::Body;
use axum::http::{Request, StatusCode};
use parallax::graph::memory::InMemoryGraphStore;
use std::sync::Arc;
use tower::ServiceExt; // oneshot

#[tokio::test]
async fn lists_all_canonical_types_with_metadata() {
    // The endpoint needs no providers/state, so the simple `app(store)` router suffices.
    let app = parallax::api::app(Arc::new(InMemoryGraphStore::default()));
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/canonical-types")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let types = v.get("types").and_then(|t| t.as_array()).unwrap();
    assert_eq!(types.len(), 20);
    let first = &types[0];
    for k in ["id", "display_name", "category", "description"] {
        assert!(first.get(k).is_some(), "missing {k}");
    }
    // neo4j_label is internal — must NOT be exposed.
    assert!(first.get("neo4j_label").is_none());
}
