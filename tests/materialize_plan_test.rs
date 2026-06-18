use parallax::materialize::floci::FlociProvider;
use parallax::materialize::plan::build_plan;
use parallax::materialize::Disposition;
use parallax::model::*;

fn res(id: &str, ct: CanonicalType, props: serde_json::Value) -> CanonicalResource {
    CanonicalResource {
        canonical_type: ct,
        provider: "aws".into(),
        native_id: id.into(),
        account_id: "acct".into(),
        region: "us-east-1".into(),
        name: id.into(),
        properties: props,
        snapshot_id: "s".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    }
}

#[test]
fn classifies_by_capability_matrix() {
    let provider = FlociProvider::new("http://localhost:4566", "us-east-1");
    let resources = vec![
        res(
            "bucket",
            CanonicalType::ObjectStorage,
            serde_json::json!({}),
        ),
        res(
            "db",
            CanonicalType::RelationalDb,
            serde_json::json!({"engine":"postgres"}),
        ),
        res(
            "fn",
            CanonicalType::ServerlessFunction,
            serde_json::json!({}),
        ),
    ];
    let plan = build_plan(&resources, &[], &provider);
    let d = |id: &str| {
        plan.resources
            .iter()
            .find(|p| p.resource.native_id == id)
            .unwrap()
            .disposition
    };
    assert_eq!(d("bucket"), Disposition::Mapped);
    assert_eq!(d("db"), Disposition::Approximated);
    assert_eq!(d("fn"), Disposition::Stubbed);
}

#[test]
fn topological_order_places_parents_before_children() {
    let provider = FlociProvider::new("http://localhost:4566", "us-east-1");
    let resources = vec![
        res(
            "subnet",
            CanonicalType::VirtualNetwork,
            serde_json::json!({"subtype":"subnet"}),
        ),
        res(
            "vpc",
            CanonicalType::VirtualNetwork,
            serde_json::json!({"subtype":"vpc"}),
        ),
        res(
            "sg",
            CanonicalType::VirtualNetwork,
            serde_json::json!({"subtype":"security_group"}),
        ),
    ];
    // vpc CONTAINS subnet, vpc CONTAINS sg
    let edges = vec![
        Edge {
            from_native_id: "vpc".into(),
            to_native_id: "subnet".into(),
            edge_type: EdgeType::Contains,
        },
        Edge {
            from_native_id: "vpc".into(),
            to_native_id: "sg".into(),
            edge_type: EdgeType::Contains,
        },
    ];
    let plan = build_plan(&resources, &edges, &provider);
    let order: Vec<&str> = plan
        .resources
        .iter()
        .map(|p| p.resource.native_id.as_str())
        .collect();
    let pos = |id: &str| order.iter().position(|x| *x == id).unwrap();
    assert!(pos("vpc") < pos("subnet"));
    assert!(pos("vpc") < pos("sg"));
}

#[test]
fn cycle_does_not_hang_and_includes_all() {
    let provider = FlociProvider::new("http://localhost:4566", "us-east-1");
    let resources = vec![
        res(
            "a",
            CanonicalType::VirtualNetwork,
            serde_json::json!({"subtype":"vpc"}),
        ),
        res(
            "b",
            CanonicalType::VirtualNetwork,
            serde_json::json!({"subtype":"subnet"}),
        ),
    ];
    let edges = vec![
        Edge {
            from_native_id: "a".into(),
            to_native_id: "b".into(),
            edge_type: EdgeType::Contains,
        },
        Edge {
            from_native_id: "b".into(),
            to_native_id: "a".into(),
            edge_type: EdgeType::Contains,
        },
    ];
    let plan = build_plan(&resources, &edges, &provider);
    assert_eq!(plan.resources.len(), 2); // cycle-safe: every resource still planned
}
