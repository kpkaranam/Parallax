use std::sync::Arc;

use parallax::discovery::collectors::default_collectors;
use parallax::discovery::providers::aws::AwsProvider;
use parallax::discovery::{DiscoveryEngine, DiscoveryScope};
use parallax::graph::memory::InMemoryGraphStore;
use parallax::graph::GraphStore;
use parallax::scope::{AccountTarget, CredentialStrategy};

/// End-to-end test against a Floci/LocalStack-compatible AWS emulator.
///
/// Skipped (with an explanatory message) unless the `PARALLAX_TEST_ENDPOINT`
/// environment variable is set.  To run locally:
///
/// ```text
/// PARALLAX_TEST_ENDPOINT=http://localhost:4566 cargo test --test emulator_e2e_test
/// ```
///
/// Emulator integration is API-boundary only — no Floci-specific SDK or
/// proprietary extension is used; any LocalStack-compatible endpoint works.
#[tokio::test]
async fn discovers_emulated_environment() {
    let Some(endpoint) = std::env::var("PARALLAX_TEST_ENDPOINT").ok() else {
        eprintln!("PARALLAX_TEST_ENDPOINT not set; skipping emulator e2e");
        return;
    };

    // Emulators accept any static credentials.
    // We build credentials directly rather than calling the unsafe set_var.
    let static_creds =
        aws_sdk_s3::config::Credentials::new("test", "test", None, None, "parallax-emulator-e2e");

    // Build an SDK config pointing at the emulator endpoint with static creds.
    let cfg = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .region(aws_config::Region::new("us-east-1"))
        .endpoint_url(&endpoint)
        .credentials_provider(static_creds)
        .load()
        .await;

    // Seed: create a bucket via S3 (force-path-style for emulator compatibility).
    let s3_conf = aws_sdk_s3::config::Builder::from(&cfg)
        .force_path_style(true)
        .build();
    let s3 = aws_sdk_s3::Client::from_conf(s3_conf);
    let _ = s3.create_bucket().bucket("parallax-e2e").send().await;

    // Seed: create a queue via SQS.
    let sqs = aws_sdk_sqs::Client::new(&cfg);
    let _ = sqs.create_queue().queue_name("parallax-e2e-q").send().await;

    // Run DiscoveryEngine with default collectors against the emulator.
    let store = Arc::new(InMemoryGraphStore::default());
    let engine = DiscoveryEngine::new(store.clone());
    let scope = DiscoveryScope {
        accounts: vec![AccountTarget {
            account_id: "000000000000".into(),
            name: "emulator".into(),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        }],
        region: "us-east-1".into(),
        endpoint_url: Some(endpoint),
        org_nodes: vec![],
    };
    let report = engine
        .run(&scope, &AwsProvider::new(default_collectors()))
        .await
        .unwrap();
    let g = store.get_graph().await.unwrap();

    assert!(
        g.nodes.iter().any(|n| n.name == "parallax-e2e"),
        "bucket not discovered; report: {report:?}"
    );
    assert!(
        g.nodes.iter().any(|n| n.name == "parallax-e2e-q"),
        "queue not discovered; report: {report:?}"
    );
}
