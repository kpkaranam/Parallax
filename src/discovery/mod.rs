pub mod aws_clients;
pub mod collectors;
pub mod edge_inference;
pub mod provider;
pub mod providers;

pub use aws_clients::AwsClients;
pub use provider::{AccountCollection, CloudProvider};

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::{GraphError, GraphStore};
use crate::model::{CanonicalResource, Edge, EdgeType, OrgNode, OrgNodeKind};
use crate::scope::AccountTarget;

#[derive(Debug, thiserror::Error)]
pub enum CollectorError {
    #[error("service error: {0}")]
    Service(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("throttled: {0}")]
    Throttled(String),
}

impl CollectorError {
    /// Returns the `error_kind` string used in `CollectorResult`.
    pub fn kind_str(&self) -> &'static str {
        match self {
            CollectorError::Service(_) => "service",
            CollectorError::AccessDenied(_) => "access_denied",
            CollectorError::Throttled(_) => "throttled",
        }
    }
}

/// Classify an AWS SDK error into the appropriate `CollectorError` variant.
///
/// - `AccessDenied*` / `UnauthorizedOperation` / `AuthorizationError*` → `AccessDenied`
/// - `Throttling*` / `TooManyRequests*` / `RequestLimitExceeded` → `Throttled`
/// - everything else → `Service`
pub fn classify_sdk_error(code: Option<&str>, msg: String) -> CollectorError {
    match code {
        Some(c)
            if c.starts_with("AccessDenied")
                || c == "UnauthorizedOperation"
                || c.starts_with("AuthorizationError") =>
        {
            CollectorError::AccessDenied(msg)
        }
        Some(c)
            // "Throttling" (query protocols) and "ThrottlingException"
            // (JSON protocols: EKS, AppMesh, SageMaker, ...) both apply.
            if c.starts_with("Throttling")
                || c.starts_with("TooManyRequests")
                || c == "RequestLimitExceeded" =>
        {
            CollectorError::Throttled(msg)
        }
        _ => CollectorError::Service(msg),
    }
}

#[derive(Debug, Default)]
pub struct CollectorOutput {
    pub resources: Vec<CanonicalResource>,
    pub edges: Vec<Edge>,
}

#[async_trait::async_trait]
pub trait Collector: Send + Sync {
    fn name(&self) -> &'static str;
    /// Errors are all-or-nothing per (account, collector): a mid-pagination
    /// failure discards that collector's partial results for the run. The
    /// engine records the failure in the report, and failed accounts are
    /// exempt from stale-marking, so previously discovered resources survive.
    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryScope {
    pub accounts: Vec<AccountTarget>,
    pub region: String,
    pub endpoint_url: Option<String>,
    /// Org hierarchy nodes to upsert before resource discovery.
    #[serde(default)]
    pub org_nodes: Vec<OrgNode>,
}

/// Pure helper: given the full set of discovered resources and all resource→resource edges
/// emitted by collectors this run, return CONTAINS edges from each `CloudAccount` org node
/// (whose `native_id` matches a resource's `account_id`) to every "top-level" resource in
/// that account — i.e. resources that received no incoming CONTAINS edge from another resource
/// in this run.
///
/// Only accounts that have a matching `CloudAccount` org node in `scope_org_nodes` produce edges.
pub fn account_containment_edges(
    resources: &[CanonicalResource],
    edges: &[Edge],
    scope_org_nodes: &[OrgNode],
) -> Vec<Edge> {
    // Build the set of account_ids that have a CloudAccount org node.
    let cloud_accounts: std::collections::HashSet<&str> = scope_org_nodes
        .iter()
        .filter(|n| n.kind == OrgNodeKind::CloudAccount)
        .map(|n| n.native_id.as_str())
        .collect();

    // Build set of resource native_ids that have an incoming CONTAINS from another resource.
    let contained_targets: std::collections::HashSet<&str> = edges
        .iter()
        .filter(|e| e.edge_type == EdgeType::Contains)
        .map(|e| e.to_native_id.as_str())
        .collect();

    resources
        .iter()
        .filter(|r| {
            cloud_accounts.contains(r.account_id.as_str())
                && !contained_targets.contains(r.native_id.as_str())
        })
        .map(|r| Edge {
            from_native_id: r.account_id.clone(),
            to_native_id: r.native_id.clone(),
            edge_type: EdgeType::Contains,
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectorResult {
    pub account_id: String,
    pub collector: String,
    pub resources: usize,
    pub edges: usize,
    pub error: Option<String>,
    /// Discriminator for the error variant: "service" | "access_denied" | "throttled", or None on
    /// success.
    pub error_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveryReport {
    pub snapshot_id: String,
    pub started_at: String,
    pub finished_at: String,
    pub collector_results: Vec<CollectorResult>,
    pub stale_marked: usize,
    /// Accounts for which all collectors succeeded and stale-marking was applied.
    #[serde(default)]
    pub accounts_stale_marked: Vec<String>,
    /// Accounts skipped from stale-marking because at least one collector returned an error.
    #[serde(default)]
    pub accounts_skipped_stale: Vec<String>,
    /// Number of resource→resource edges removed because they were not re-observed
    /// in this snapshot and neither endpoint belonged to a failed account.
    #[serde(default)]
    pub edges_swept: usize,
    /// Error (if any) writing the historical snapshot; discovery still succeeds.
    #[serde(default)]
    pub archive_error: Option<String>,
    /// Number of old snapshots pruned by retention this run.
    #[serde(default)]
    pub snapshots_pruned: usize,
}

pub struct DiscoveryEngine {
    store: Arc<dyn GraphStore>,
    archive: Option<Arc<dyn crate::graph::archive::SnapshotArchive>>,
}

impl DiscoveryEngine {
    pub fn new(store: Arc<dyn GraphStore>) -> Self {
        Self {
            store,
            archive: None,
        }
    }

    pub fn with_archive(
        store: Arc<dyn GraphStore>,
        archive: Arc<dyn crate::graph::archive::SnapshotArchive>,
    ) -> Self {
        Self {
            store,
            archive: Some(archive),
        }
    }

    pub async fn run(
        &self,
        scope: &DiscoveryScope,
        provider: &dyn crate::discovery::provider::CloudProvider,
    ) -> Result<DiscoveryReport, GraphError> {
        if scope.accounts.is_empty() {
            return Err(GraphError::Backend(
                "discovery scope contains no accounts".into(),
            ));
        }
        let snapshot_id = uuid::Uuid::new_v4().to_string();
        let started_at = chrono::Utc::now().to_rfc3339();
        let mut collector_results: Vec<CollectorResult> = Vec::new();
        let mut all_resources: Vec<CanonicalResource> = Vec::new();
        let mut all_edges: Vec<Edge> = Vec::new();
        // Accounts where at least one collector errored this run.
        let mut failed_accounts: std::collections::HashSet<String> = Default::default();

        for account in &scope.accounts {
            let collection = provider
                .collect_account(account, &scope.region, scope.endpoint_url.as_deref())
                .await;
            if collection.failed {
                failed_accounts.insert(account.account_id.clone());
            }
            collector_results.extend(collection.collector_results);
            all_resources.extend(collection.resources);
            all_edges.extend(collection.edges);
        }

        // Partition accounts into those eligible for stale-marking and those skipped.
        let mut accounts_stale_marked: Vec<String> = Vec::new();
        let mut accounts_skipped_stale: Vec<String> = Vec::new();
        for account in &scope.accounts {
            if failed_accounts.contains(&account.account_id) {
                accounts_skipped_stale.push(account.account_id.clone());
            } else {
                accounts_stale_marked.push(account.account_id.clone());
            }
        }

        // Post-collection inference pass: derive additional edges from resource
        // properties (IAM policies, trust policies, KMS refs, CDN origins, DNS
        // targets, and Lambda env vars). Edges to undiscovered targets are
        // dropped by the store (existing contract) — no special handling here.
        all_edges.extend(provider.infer_edges(&all_resources));

        // Upsert org hierarchy nodes before resources so CloudAccount nodes exist
        // when account_containment_edges are stored via upsert_account_edges.
        if !scope.org_nodes.is_empty() {
            self.store.upsert_org_tree(&scope.org_nodes).await?;
        }

        // One uniform timestamp per snapshot (end of collection), so a
        // snapshot's resources are temporally coherent rather than per-call.
        let discovered_at = chrono::Utc::now().to_rfc3339();
        for r in &mut all_resources {
            r.snapshot_id = snapshot_id.clone();
            r.discovered_at = discovered_at.clone();
            r.state = crate::model::ResourceState::Active;
        }
        self.store.upsert_resources(&all_resources).await?;
        self.store.upsert_edges(&all_edges, &snapshot_id).await?;

        // Emit CloudAccount → top-level-resource CONTAINS edges.
        let acct_edges = account_containment_edges(&all_resources, &all_edges, &scope.org_nodes);
        if !acct_edges.is_empty() {
            self.store.upsert_account_edges(&acct_edges).await?;
        }
        // Skip-list semantics: failed accounts are protected; everything else
        // (including accounts that left the scope entirely) is swept.
        let stale_marked = self
            .store
            .mark_stale_except(&snapshot_id, &accounts_skipped_stale)
            .await?;
        let edges_swept = self
            .store
            .sweep_stale_edges(&snapshot_id, &accounts_skipped_stale)
            .await?;

        // Historical snapshot archive (M6a). Best-effort: a failure is reported
        // but does not fail discovery — the live graph is authoritative.
        let mut archive_error = None;
        let mut snapshots_pruned = 0;
        if let Some(archive) = &self.archive {
            let snapshot = crate::graph::archive::ArchivedSnapshot {
                snapshot_id: snapshot_id.clone(),
                discovered_at: discovered_at.clone(),
                provenance: crate::graph::archive::Provenance {
                    covered_account_ids: accounts_stale_marked.clone(),
                    skipped_account_ids: accounts_skipped_stale.clone(),
                },
                resources: all_resources.clone(),
                edges: all_edges.clone(),
            };
            match archive
                .write_snapshot(snapshot, crate::graph::archive::max_snapshots())
                .await
            {
                Ok(pruned) => snapshots_pruned = pruned,
                Err(e) => archive_error = Some(e.to_string()),
            }
        }

        Ok(DiscoveryReport {
            snapshot_id,
            started_at,
            finished_at: chrono::Utc::now().to_rfc3339(),
            collector_results,
            stale_marked,
            accounts_stale_marked,
            accounts_skipped_stale,
            edges_swept,
            archive_error,
            snapshots_pruned,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::providers::aws::AwsProvider;
    use crate::model::{CanonicalType, OrgNodeKind, ResourceState};
    use std::sync::Arc;

    fn res(native_id: &str, account_id: &str) -> CanonicalResource {
        CanonicalResource {
            canonical_type: CanonicalType::VirtualNetwork,
            provider: "aws".into(),
            native_id: native_id.into(),
            account_id: account_id.into(),
            region: "us-east-1".into(),
            name: native_id.into(),
            properties: serde_json::json!({}),
            snapshot_id: "snap-1".into(),
            state: ResourceState::Active,
            discovered_at: "2026-06-11T00:00:00Z".into(),
        }
    }

    fn cloud_account(account_id: &str) -> OrgNode {
        OrgNode {
            kind: OrgNodeKind::CloudAccount,
            native_id: account_id.into(),
            name: account_id.into(),
            parent_native_id: None,
        }
    }

    #[test]
    fn account_containment_vpc_only_when_subnet_is_contained() {
        // VPC (vpc-1) contains subnet (subnet-1).
        // Only VPC should get an account→resource CONTAINS edge.
        let vpc = res("vpc-1", "111111111111");
        let subnet = {
            let mut r = res("subnet-1", "111111111111");
            r.canonical_type = CanonicalType::VirtualNetwork;
            r
        };
        let resources = vec![vpc.clone(), subnet.clone()];
        let edges = vec![Edge {
            from_native_id: "vpc-1".into(),
            to_native_id: "subnet-1".into(),
            edge_type: EdgeType::Contains,
        }];
        let org_nodes = vec![cloud_account("111111111111")];
        let result = account_containment_edges(&resources, &edges, &org_nodes);
        assert_eq!(result.len(), 1, "only the VPC should have an account edge");
        assert_eq!(result[0].from_native_id, "111111111111");
        assert_eq!(result[0].to_native_id, "vpc-1");
        assert_eq!(result[0].edge_type, EdgeType::Contains);
    }

    #[test]
    fn account_containment_no_edge_when_no_cloud_account_node() {
        // No CloudAccount org node → no account edges.
        let vpc = res("vpc-1", "111111111111");
        let result = account_containment_edges(&[vpc], &[], &[]);
        assert!(result.is_empty());
    }

    #[test]
    fn account_containment_all_top_level_when_no_resource_edges() {
        // Two resources, no resource→resource edges → both get account edges.
        let resources = vec![res("r1", "acct-1"), res("r2", "acct-1")];
        let org_nodes = vec![cloud_account("acct-1")];
        let result = account_containment_edges(&resources, &[], &org_nodes);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn classify_access_denied_exact() {
        let err = classify_sdk_error(Some("AccessDenied"), "not allowed".into());
        assert!(matches!(err, CollectorError::AccessDenied(_)));
        assert_eq!(err.kind_str(), "access_denied");
    }

    #[test]
    fn classify_access_denied_prefix() {
        let err = classify_sdk_error(Some("AccessDeniedException"), "nope".into());
        assert!(matches!(err, CollectorError::AccessDenied(_)));
    }

    #[test]
    fn classify_unauthorized_operation() {
        let err = classify_sdk_error(Some("UnauthorizedOperation"), "denied".into());
        assert!(matches!(err, CollectorError::AccessDenied(_)));
    }

    #[test]
    fn classify_authorization_error_prefix() {
        let err = classify_sdk_error(Some("AuthorizationErrorException"), "denied".into());
        assert!(matches!(err, CollectorError::AccessDenied(_)));
    }

    #[test]
    fn classify_throttling() {
        let err = classify_sdk_error(Some("Throttling"), "slow down".into());
        assert!(matches!(err, CollectorError::Throttled(_)));
        assert_eq!(err.kind_str(), "throttled");
    }

    #[test]
    fn classify_throttling_exception_json_protocol() {
        let err = classify_sdk_error(Some("ThrottlingException"), "slow down".into());
        assert!(matches!(err, CollectorError::Throttled(_)));
    }

    #[test]
    fn classify_too_many_requests_prefix() {
        let err = classify_sdk_error(Some("TooManyRequestsException"), "rate limited".into());
        assert!(matches!(err, CollectorError::Throttled(_)));
    }

    #[test]
    fn classify_request_limit_exceeded() {
        let err = classify_sdk_error(Some("RequestLimitExceeded"), "limit".into());
        assert!(matches!(err, CollectorError::Throttled(_)));
    }

    #[test]
    fn classify_unknown_code_falls_to_service() {
        let err = classify_sdk_error(Some("SomeOtherError"), "unexpected".into());
        assert!(matches!(err, CollectorError::Service(_)));
        assert_eq!(err.kind_str(), "service");
    }

    #[test]
    fn classify_no_code_falls_to_service() {
        let err = classify_sdk_error(None, "no code available".into());
        assert!(matches!(err, CollectorError::Service(_)));
    }

    #[tokio::test]
    async fn run_with_archive_writes_a_snapshot() {
        use crate::graph::archive::SnapshotArchive;
        use crate::graph::memory::InMemoryGraphStore;
        use crate::scope::{AccountTarget, CredentialStrategy};

        struct OneRes;
        #[async_trait::async_trait]
        impl Collector for OneRes {
            fn name(&self) -> &'static str {
                "one"
            }
            async fn collect(
                &self,
                _c: &AwsClients,
                account: &AccountTarget,
                region: &str,
            ) -> Result<CollectorOutput, CollectorError> {
                Ok(CollectorOutput {
                    resources: vec![CanonicalResource {
                        canonical_type: CanonicalType::ObjectStorage,
                        provider: "aws".into(),
                        native_id: format!("arn:{}", account.account_id),
                        account_id: account.account_id.clone(),
                        region: region.into(),
                        name: "bucket".into(),
                        properties: serde_json::json!({}),
                        snapshot_id: String::new(),
                        state: ResourceState::Active,
                        discovered_at: String::new(),
                    }],
                    edges: vec![],
                })
            }
        }

        let store = Arc::new(InMemoryGraphStore::default());
        let engine = DiscoveryEngine::with_archive(store.clone(), store.clone());
        let scope = DiscoveryScope {
            accounts: vec![AccountTarget {
                account_id: "111111111111".into(),
                name: "t".into(),
                org_path: "/root".into(),
                credential_strategy: CredentialStrategy::Ambient,
            }],
            region: "us-east-1".into(),
            endpoint_url: None,
            org_nodes: vec![],
        };
        let report = engine
            .run(&scope, &AwsProvider::new(vec![Box::new(OneRes)]))
            .await
            .unwrap();

        let list = store.list_snapshots().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].snapshot_id, report.snapshot_id);
        assert!(report.archive_error.is_none());
        let c = store
            .get_snapshot_resources(&report.snapshot_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c.resources.len(), 1);
        assert_eq!(
            c.provenance.covered_account_ids,
            vec!["111111111111".to_string()]
        );
    }
}
