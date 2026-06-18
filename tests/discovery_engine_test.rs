use std::sync::Arc;

use parallax::discovery::providers::aws::AwsProvider;
use parallax::discovery::{
    Collector, CollectorError, CollectorOutput, DiscoveryEngine, DiscoveryScope,
};
use parallax::graph::memory::InMemoryGraphStore;
use parallax::graph::GraphStore;
use parallax::model::*;
use parallax::scope::{AccountTarget, CredentialStrategy};

fn org_node(kind: OrgNodeKind, id: &str, parent: Option<&str>) -> OrgNode {
    OrgNode {
        kind,
        native_id: id.into(),
        name: id.into(),
        parent_native_id: parent.map(str::to_owned),
    }
}

fn account(id: &str) -> AccountTarget {
    AccountTarget {
        account_id: id.into(),
        name: id.into(),
        org_path: "/root".into(),
        credential_strategy: CredentialStrategy::Ambient,
    }
}

struct StubCollector {
    name: &'static str,
    /// If set, the collector fails for every account.
    fail: bool,
    /// If set, the collector fails only when the account_id matches this value.
    fail_for_account: Option<&'static str>,
}

impl StubCollector {
    fn always_ok(name: &'static str) -> Self {
        Self {
            name,
            fail: false,
            fail_for_account: None,
        }
    }

    fn always_fail(name: &'static str) -> Self {
        Self {
            name,
            fail: true,
            fail_for_account: None,
        }
    }

    fn fail_for(name: &'static str, account_id: &'static str) -> Self {
        Self {
            name,
            fail: false,
            fail_for_account: Some(account_id),
        }
    }
}

#[async_trait::async_trait]
impl Collector for StubCollector {
    fn name(&self) -> &'static str {
        self.name
    }
    async fn collect(
        &self,
        _clients: &parallax::discovery::AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        if self.fail {
            return Err(CollectorError::Service("simulated".into()));
        }
        if self
            .fail_for_account
            .map(|id| id == account.account_id)
            .unwrap_or(false)
        {
            return Err(CollectorError::Service("simulated for account".into()));
        }
        Ok(CollectorOutput {
            resources: vec![CanonicalResource {
                canonical_type: CanonicalType::ObjectStorage,
                provider: "aws".into(),
                native_id: format!("arn:{}:{}:{}", self.name, account.account_id, region),
                account_id: account.account_id.clone(),
                region: region.into(),
                name: self.name.into(),
                properties: serde_json::json!({}),
                snapshot_id: String::new(),   // engine stamps this
                state: ResourceState::Active, // engine keeps active
                discovered_at: String::new(), // engine stamps this
            }],
            edges: vec![],
        })
    }
}

#[tokio::test]
async fn engine_stamps_snapshot_and_tolerates_collector_failure() {
    let store = Arc::new(InMemoryGraphStore::default());
    let engine = DiscoveryEngine::new(store.clone());
    let collectors: Vec<Box<dyn Collector>> = vec![
        Box::new(StubCollector::always_ok("ok1")),
        Box::new(StubCollector::always_fail("boom")),
        Box::new(StubCollector::always_ok("ok2")),
    ];
    let scope = DiscoveryScope {
        accounts: vec![account("111111111111"), account("222222222222")],
        region: "us-east-1".into(),
        endpoint_url: None,
        org_nodes: vec![],
    };

    let report = engine
        .run(&scope, &AwsProvider::new(collectors))
        .await
        .unwrap();

    // 2 accounts x 2 successful collectors
    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 4);
    assert!(g.nodes.iter().all(|n| n.snapshot_id == report.snapshot_id));
    assert!(g.nodes.iter().all(|n| !n.discovered_at.is_empty()));

    // failures recorded per account+collector, run does not abort
    assert_eq!(report.collector_results.len(), 6); // 2 accounts x 3 collectors
    let failures: Vec<_> = report
        .collector_results
        .iter()
        .filter(|c| c.error.is_some())
        .collect();
    assert_eq!(failures.len(), 2);
    assert!(failures.iter().all(|f| f.collector == "boom"));
}

#[tokio::test]
async fn second_run_marks_previous_snapshot_stale() {
    let store = Arc::new(InMemoryGraphStore::default());
    let engine = DiscoveryEngine::new(store.clone());
    let scope = DiscoveryScope {
        accounts: vec![account("111111111111")],
        region: "us-east-1".into(),
        endpoint_url: None,
        org_nodes: vec![],
    };
    let r1 = engine
        .run(
            &scope,
            &AwsProvider::new(vec![Box::new(StubCollector::always_ok("ok1"))]),
        )
        .await
        .unwrap();
    let r2 = engine
        .run(
            &scope,
            &AwsProvider::new(vec![Box::new(StubCollector::always_ok("ok1"))]),
        )
        .await
        .unwrap();
    assert_ne!(r1.snapshot_id, r2.snapshot_id);
    let g = store.get_graph().await.unwrap();
    // same native_id rediscovered -> still one node, active under the new snapshot
    assert_eq!(g.nodes.len(), 1);
    assert_eq!(g.nodes[0].state, ResourceState::Active);
    assert_eq!(g.nodes[0].snapshot_id, r2.snapshot_id);
}

/// One collector fails for account B only. Account A's old resource should be
/// stale-marked on the second run; account B's old resource must stay Active.
/// The report must list account A in `accounts_stale_marked` and account B in
/// `accounts_skipped_stale`.
#[tokio::test]
async fn partial_failure_skips_stale_mark_for_failed_account() {
    let store = Arc::new(InMemoryGraphStore::default());
    let engine = DiscoveryEngine::new(store.clone());

    // First run: both accounts, no failures — each gets one resource.
    let scope = DiscoveryScope {
        accounts: vec![account("account-a"), account("account-b")],
        region: "us-east-1".into(),
        endpoint_url: None,
        org_nodes: vec![],
    };
    let r1 = engine
        .run(
            &scope,
            &AwsProvider::new(vec![Box::new(StubCollector::always_ok("col"))]),
        )
        .await
        .unwrap();
    assert_eq!(store.get_graph().await.unwrap().nodes.len(), 2);

    // Both accounts should have been stale-marked (all collectors succeeded).
    assert!(r1.accounts_stale_marked.contains(&"account-a".to_string()));
    assert!(r1.accounts_stale_marked.contains(&"account-b".to_string()));
    assert!(r1.accounts_skipped_stale.is_empty());

    // Second run: collector fails for account B only.
    let r2 = engine
        .run(
            &scope,
            &AwsProvider::new(vec![Box::new(StubCollector::fail_for("col", "account-b"))]),
        )
        .await
        .unwrap();

    // account-a resource was rediscovered under the new snapshot → stays Active.
    // account-b resource was NOT rediscovered (collector failed) → must stay Active (not stale).
    let g = store.get_graph().await.unwrap();
    assert_eq!(g.nodes.len(), 2, "both resources still present");

    let res_a = g
        .nodes
        .iter()
        .find(|n| n.account_id == "account-a")
        .expect("account-a resource");
    let res_b = g
        .nodes
        .iter()
        .find(|n| n.account_id == "account-b")
        .expect("account-b resource");

    assert_eq!(
        res_a.state,
        ResourceState::Active,
        "account-a resource rediscovered — must be Active"
    );
    assert_eq!(
        res_b.state,
        ResourceState::Active,
        "account-b collector failed — resource must NOT be stale-marked"
    );

    // Verify report categorization.
    assert!(
        r2.accounts_stale_marked.contains(&"account-a".to_string()),
        "account-a should be in accounts_stale_marked"
    );
    assert!(
        r2.accounts_skipped_stale.contains(&"account-b".to_string()),
        "account-b should be in accounts_skipped_stale"
    );
    assert!(
        !r2.accounts_stale_marked.contains(&"account-b".to_string()),
        "account-b must NOT be in accounts_stale_marked"
    );
}

/// Engine upserts org tree and emits CloudAccount→top-level-resource CONTAINS edges.
/// VPC (top-level) and subnet (contained by VPC) in same account:
/// account should contain VPC only, not subnet.
#[tokio::test]
async fn engine_upserts_account_containment_edge() {
    use parallax::model::{EdgeType, OrgNodeKind};

    let store = Arc::new(InMemoryGraphStore::default());
    let engine = DiscoveryEngine::new(store.clone());

    struct VpcSubnetCollector;

    #[async_trait::async_trait]
    impl Collector for VpcSubnetCollector {
        fn name(&self) -> &'static str {
            "vpc_subnet"
        }
        async fn collect(
            &self,
            _clients: &parallax::discovery::AwsClients,
            account: &AccountTarget,
            region: &str,
        ) -> Result<CollectorOutput, CollectorError> {
            let vpc = CanonicalResource {
                canonical_type: CanonicalType::VirtualNetwork,
                provider: "aws".into(),
                native_id: format!("vpc-{}", account.account_id),
                account_id: account.account_id.clone(),
                region: region.into(),
                name: "main-vpc".into(),
                properties: serde_json::json!({}),
                snapshot_id: String::new(),
                state: ResourceState::Active,
                discovered_at: String::new(),
            };
            let subnet = CanonicalResource {
                canonical_type: CanonicalType::VirtualNetwork,
                provider: "aws".into(),
                native_id: format!("subnet-{}", account.account_id),
                account_id: account.account_id.clone(),
                region: region.into(),
                name: "main-subnet".into(),
                properties: serde_json::json!({}),
                snapshot_id: String::new(),
                state: ResourceState::Active,
                discovered_at: String::new(),
            };
            let vpc_contains_subnet = Edge {
                from_native_id: format!("vpc-{}", account.account_id),
                to_native_id: format!("subnet-{}", account.account_id),
                edge_type: EdgeType::Contains,
            };
            Ok(CollectorOutput {
                resources: vec![vpc, subnet],
                edges: vec![vpc_contains_subnet],
            })
        }
    }

    let account_id = "111111111111";
    let scope = DiscoveryScope {
        accounts: vec![account(account_id)],
        region: "us-east-1".into(),
        endpoint_url: None,
        org_nodes: vec![org_node(OrgNodeKind::CloudAccount, account_id, None)],
    };
    engine
        .run(
            &scope,
            &AwsProvider::new(vec![Box::new(VpcSubnetCollector)]),
        )
        .await
        .unwrap();

    let g = store.get_graph().await.unwrap();

    // Verify org node is present.
    assert_eq!(g.org_nodes.len(), 1);
    assert_eq!(g.org_nodes[0].kind, OrgNodeKind::CloudAccount);

    // VPC→subnet CONTAINS edge from collector.
    let vpc_subnet_edge = g.edges.iter().any(|e| {
        e.from_native_id == format!("vpc-{account_id}")
            && e.to_native_id == format!("subnet-{account_id}")
            && e.edge_type == EdgeType::Contains
    });
    assert!(vpc_subnet_edge, "vpc→subnet CONTAINS edge must exist");

    // Account→VPC CONTAINS edge (VPC is top-level, no incoming CONTAINS from
    // resource) — carried in account_edges, never in resource edges.
    let acct_vpc_edge = g.account_edges.iter().any(|e| {
        e.from_native_id == account_id
            && e.to_native_id == format!("vpc-{account_id}")
            && e.edge_type == EdgeType::Contains
    });
    assert!(acct_vpc_edge, "account→vpc CONTAINS edge must exist");
    assert!(
        g.edges.iter().all(|e| e.from_native_id != account_id),
        "account edges must not leak into resource edges"
    );

    // Account→subnet edge must NOT exist (subnet is contained by VPC).
    let acct_subnet_edge = g.account_edges.iter().any(|e| {
        e.from_native_id == account_id && e.to_native_id == format!("subnet-{account_id}")
    });
    assert!(!acct_subnet_edge, "account→subnet edge must NOT exist");
}
