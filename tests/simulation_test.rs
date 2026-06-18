use std::sync::Arc;

use parallax::graph::memory::InMemoryGraphStore;
use parallax::graph::GraphStore;
use parallax::model::*;
use parallax::simulation::blast_radius::BlastRadius;
use parallax::simulation::{Severity, Simulation, SimulationInput};

fn res(id: &str, ct: CanonicalType) -> CanonicalResource {
    CanonicalResource {
        canonical_type: ct,
        provider: "aws".into(),
        native_id: id.into(),
        account_id: "acct".into(),
        region: "us-east-1".into(),
        name: id.into(),
        properties: serde_json::json!({}),
        snapshot_id: "s".into(),
        state: ResourceState::Active,
        discovered_at: "t".into(),
    }
}

#[tokio::test]
async fn blast_radius_finds_transitive_dependents() {
    let store = Arc::new(InMemoryGraphStore::default());
    // db <-READS_FROM- api <-ROUTES_TO- lb ;  db -ENCRYPTS_WITH-> key
    store
        .upsert_resources(&[
            res("db", CanonicalType::RelationalDb),
            res("api", CanonicalType::ServerlessFunction),
            res("lb", CanonicalType::LoadBalancer),
            res("key", CanonicalType::KeyManagement),
        ])
        .await
        .unwrap();
    store
        .upsert_edges(
            &[
                Edge {
                    from_native_id: "api".into(),
                    to_native_id: "db".into(),
                    edge_type: EdgeType::ReadsFrom,
                },
                Edge {
                    from_native_id: "lb".into(),
                    to_native_id: "api".into(),
                    edge_type: EdgeType::RoutesTo,
                },
                Edge {
                    from_native_id: "db".into(),
                    to_native_id: "key".into(),
                    edge_type: EdgeType::EncryptsWith,
                },
            ],
            "s",
        )
        .await
        .unwrap();

    let sim = BlastRadius::new(store.clone());
    let result = sim
        .run(&SimulationInput::Node {
            native_id: "db".into(),
        })
        .await
        .unwrap();

    let ids: std::collections::HashSet<&str> = result
        .impacted
        .iter()
        .map(|i| i.native_id.as_str())
        .collect();
    // db is seed; api reads from db; lb routes to api -> all impacted. key is a
    // dependency OF db, not a dependent, so key is NOT impacted.
    assert!(ids.contains("db"));
    assert!(ids.contains("api"));
    assert!(ids.contains("lb"));
    assert!(!ids.contains("key"));

    let seed = result
        .impacted
        .iter()
        .find(|i| i.native_id == "db")
        .unwrap();
    assert!(seed.is_seed);
    assert_eq!(seed.distance, 0);
    let api = result
        .impacted
        .iter()
        .find(|i| i.native_id == "api")
        .unwrap();
    assert_eq!(api.distance, 1);
    let lb = result
        .impacted
        .iter()
        .find(|i| i.native_id == "lb")
        .unwrap();
    assert_eq!(lb.distance, 2);
}

#[tokio::test]
async fn contains_propagates_to_children() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[
            res("vpc", CanonicalType::VirtualNetwork),
            res("inst", CanonicalType::VirtualMachine),
        ])
        .await
        .unwrap();
    store
        .upsert_edges(
            &[Edge {
                from_native_id: "vpc".into(),
                to_native_id: "inst".into(),
                edge_type: EdgeType::Contains,
            }],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    let r = sim
        .run(&SimulationInput::Node {
            native_id: "vpc".into(),
        })
        .await
        .unwrap();
    let ids: std::collections::HashSet<&str> =
        r.impacted.iter().map(|i| i.native_id.as_str()).collect();
    assert!(
        ids.contains("inst"),
        "VPC failure must reach contained instance"
    );
}

#[tokio::test]
async fn multi_az_database_is_degraded_for_single_az_outage() {
    let store = Arc::new(InMemoryGraphStore::default());
    let mut db = res("db", CanonicalType::RelationalDb);
    db.properties = serde_json::json!({"engine": "postgres", "multi_az": true});
    // a subnet in the failing AZ; db is CONTAINS-ed by the subnet (subnet -> db).
    // Single-AZ outage seeds the subnet; db is a child but multi_az -> degraded, not down.
    let mut subnet = res("subnet-a", CanonicalType::VirtualNetwork);
    subnet.properties = serde_json::json!({"subtype": "subnet", "availability_zone": "us-east-1a"});
    store.upsert_resources(&[db, subnet]).await.unwrap();
    store
        .upsert_edges(
            &[Edge {
                from_native_id: "subnet-a".into(),
                to_native_id: "db".into(),
                edge_type: EdgeType::Contains,
            }],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    let r = sim
        .run(&SimulationInput::AvailabilityZone {
            az: "us-east-1a".into(),
        })
        .await
        .unwrap();
    let db = r.impacted.iter().find(|i| i.native_id == "db").unwrap();
    assert_eq!(
        db.severity,
        Severity::Degraded,
        "multi-AZ db survives single-AZ outage"
    );
}

#[tokio::test]
async fn load_balancer_with_surviving_target_is_degraded() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[
            res("lb", CanonicalType::LoadBalancer),
            res("t1", CanonicalType::VirtualMachine),
            res("t2", CanonicalType::VirtualMachine),
        ])
        .await
        .unwrap();
    // lb ROUTES_TO t1 and t2; only t1 fails -> lb degraded (t2 survives)
    store
        .upsert_edges(
            &[
                Edge {
                    from_native_id: "lb".into(),
                    to_native_id: "t1".into(),
                    edge_type: EdgeType::RoutesTo,
                },
                Edge {
                    from_native_id: "lb".into(),
                    to_native_id: "t2".into(),
                    edge_type: EdgeType::RoutesTo,
                },
            ],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    let r = sim
        .run(&SimulationInput::Node {
            native_id: "t1".into(),
        })
        .await
        .unwrap();
    let lb = r.impacted.iter().find(|i| i.native_id == "lb").unwrap();
    assert_eq!(lb.severity, Severity::Degraded);
}

#[tokio::test]
async fn load_balancer_with_all_targets_down_is_down() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[
            res("lb", CanonicalType::LoadBalancer),
            res("t1", CanonicalType::VirtualMachine),
        ])
        .await
        .unwrap();
    store
        .upsert_edges(
            &[Edge {
                from_native_id: "lb".into(),
                to_native_id: "t1".into(),
                edge_type: EdgeType::RoutesTo,
            }],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    let r = sim
        .run(&SimulationInput::Node {
            native_id: "t1".into(),
        })
        .await
        .unwrap();
    let lb = r.impacted.iter().find(|i| i.native_id == "lb").unwrap();
    assert_eq!(lb.severity, Severity::Down);
}

#[tokio::test]
async fn resource_reached_only_via_soft_edge_is_at_risk() {
    let store = Arc::new(InMemoryGraphStore::default());
    store
        .upsert_resources(&[
            res("sg", CanonicalType::VirtualNetwork),
            res("inst", CanonicalType::VirtualMachine),
        ])
        .await
        .unwrap();
    // sg ALLOWS inst; sg fails -> inst at_risk (network posture weakened, not down)
    store
        .upsert_edges(
            &[Edge {
                from_native_id: "sg".into(),
                to_native_id: "inst".into(),
                edge_type: EdgeType::Allows,
            }],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    let r = sim
        .run(&SimulationInput::Node {
            native_id: "sg".into(),
        })
        .await
        .unwrap();
    let inst = r.impacted.iter().find(|i| i.native_id == "inst").unwrap();
    assert_eq!(inst.severity, Severity::AtRisk);
}

#[tokio::test]
async fn seed_is_always_down() {
    let store = Arc::new(InMemoryGraphStore::default());
    let mut db = res("db", CanonicalType::RelationalDb);
    db.properties = serde_json::json!({"multi_az": true});
    store.upsert_resources(&[db]).await.unwrap();
    let sim = BlastRadius::new(store.clone());
    // even a multi-AZ db, when it is itself the seed, is down
    let r = sim
        .run(&SimulationInput::Node {
            native_id: "db".into(),
        })
        .await
        .unwrap();
    assert_eq!(r.impacted[0].severity, Severity::Down);
}

#[tokio::test]
async fn node_reached_via_soft_and_hard_edges_is_down() {
    // The point of computing reached-via AFTER the full failed set is known:
    // a node reached by a soft edge (would be at_risk alone) but ALSO by a hard
    // dependency edge must end up `down`.
    let store = Arc::new(InMemoryGraphStore::default());
    // sg and db are in the seeded account; inst is in another account so it is
    // a dependent (reached), not itself a seed.
    let sg = res("sg", CanonicalType::VirtualNetwork);
    let db = res("db", CanonicalType::RelationalDb);
    let mut inst = res("inst", CanonicalType::VirtualMachine);
    inst.account_id = "other".into();
    store.upsert_resources(&[sg, db, inst]).await.unwrap();
    // sg ALLOWS inst (soft, Along: sg fails -> inst at_risk)
    // inst READS_FROM db (hard, Against: db fails -> inst down)
    store
        .upsert_edges(
            &[
                Edge {
                    from_native_id: "sg".into(),
                    to_native_id: "inst".into(),
                    edge_type: EdgeType::Allows,
                },
                Edge {
                    from_native_id: "inst".into(),
                    to_native_id: "db".into(),
                    edge_type: EdgeType::ReadsFrom,
                },
            ],
            "s",
        )
        .await
        .unwrap();
    let sim = BlastRadius::new(store.clone());
    // Seed the account holding sg and db. inst (other account) is reached via
    // ALLOWS (soft) from sg and READS_FROM (hard) from db.
    let r = sim
        .run(&SimulationInput::Account {
            account_id: "acct".into(),
        })
        .await
        .unwrap();
    let inst = r.impacted.iter().find(|i| i.native_id == "inst").unwrap();
    assert_eq!(
        inst.severity,
        Severity::Down,
        "soft+hard reach must classify as down, not at_risk"
    );
}
