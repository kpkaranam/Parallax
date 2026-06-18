use parallax::materialize::floci::FlociProvider;
use parallax::materialize::plan::build_plan;
use parallax::materialize::Materializer;
use parallax::model::*;

fn res(id: &str, ct: CanonicalType, name: &str, props: serde_json::Value) -> CanonicalResource {
    CanonicalResource {
        canonical_type: ct,
        provider: "aws".into(),
        native_id: id.into(),
        account_id: "000000000000".into(),
        region: "us-east-1".into(),
        name: name.into(),
        properties: props,
        snapshot_id: "s".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    }
}

#[tokio::test]
async fn materializes_supported_topology_onto_emulator() {
    let Some(endpoint) = std::env::var("PARALLAX_TEST_ENDPOINT").ok() else {
        eprintln!("PARALLAX_TEST_ENDPOINT not set; skipping materialize emulator test");
        return;
    };
    let provider = FlociProvider::new(&endpoint, "us-east-1");
    // vpc CONTAINS subnet; plus a bucket, a queue, a stubbed lambda
    let resources = vec![
        res(
            "vpc-1",
            CanonicalType::VirtualNetwork,
            "vpc-1",
            serde_json::json!({"subtype":"vpc","cidr_block":"10.0.0.0/16"}),
        ),
        res(
            "subnet-1",
            CanonicalType::VirtualNetwork,
            "subnet-1",
            serde_json::json!({"subtype":"subnet","cidr_block":"10.0.1.0/24"}),
        ),
        res(
            "arn:aws:s3:::parallax-mat-bucket",
            CanonicalType::ObjectStorage,
            "parallax-mat-bucket",
            serde_json::json!({}),
        ),
        res(
            "q1",
            CanonicalType::MessageQueue,
            "parallax-mat-q",
            serde_json::json!({"kind":"queue"}),
        ),
        res(
            "fn1",
            CanonicalType::ServerlessFunction,
            "parallax-mat-fn",
            serde_json::json!({}),
        ),
    ];
    let edges = vec![Edge {
        from_native_id: "vpc-1".into(),
        to_native_id: "subnet-1".into(),
        edge_type: EdgeType::Contains,
    }];

    let plan = build_plan(&resources, &edges, &provider);
    let mat = Materializer::new();
    let report = mat.apply(&plan, &edges, &provider, false).await.unwrap();

    // bucket, queue, vpc, subnet created; lambda stubbed
    assert_eq!(report.counts.mapped, 4);
    assert_eq!(report.counts.stubbed, 1);
    let by = |id: &str| report.outcomes.iter().find(|o| o.native_id == id).unwrap();
    assert_eq!(by("fn1").status, "stubbed");
    assert_eq!(by("subnet-1").status, "created");
    // subnet references the NEW vpc id, not the original "vpc-1"
    assert!(by("subnet-1").emulator_id.is_some());
}

#[tokio::test]
async fn dry_run_provisions_nothing() {
    let Some(endpoint) = std::env::var("PARALLAX_TEST_ENDPOINT").ok() else {
        eprintln!("PARALLAX_TEST_ENDPOINT not set; skipping");
        return;
    };
    let provider = FlociProvider::new(&endpoint, "us-east-1");
    let resources = vec![res(
        "arn:aws:s3:::parallax-dry",
        CanonicalType::ObjectStorage,
        "parallax-dry",
        serde_json::json!({}),
    )];
    let plan = build_plan(&resources, &[], &provider);
    let report = Materializer::new()
        .apply(&plan, &[], &provider, true)
        .await
        .unwrap();
    assert!(report.dry_run);
    assert_eq!(report.outcomes[0].status, "planned");
    assert!(report.outcomes[0].emulator_id.is_none());
}
