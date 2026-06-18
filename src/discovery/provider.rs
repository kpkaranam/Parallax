use async_trait::async_trait;

use crate::discovery::CollectorResult;
use crate::model::{CanonicalResource, Edge};
use crate::scope::AccountTarget;

/// One account/project's collection result, handed back to the engine.
pub struct AccountCollection {
    /// Per-collector outcomes, for the discovery report.
    pub collector_results: Vec<CollectorResult>,
    pub resources: Vec<CanonicalResource>,
    /// Structural edges emitted during collection.
    pub edges: Vec<Edge>,
    /// True if any collector errored (drives skip-list / stale protection).
    pub failed: bool,
}

/// A cloud provider: encapsulates client creation, collectors, and edge
/// inference for one cloud. The `DiscoveryEngine` is otherwise provider-agnostic.
#[async_trait]
pub trait CloudProvider: Send + Sync {
    /// Stable id ("aws" | "gcp"), used for selection and stamped on resources.
    fn id(&self) -> &str;

    /// Discover one account/project. The provider builds its own clients and runs
    /// its own collectors internally. `endpoint_url` is an optional endpoint
    /// override (AWS uses it for the Floci/LocalStack emulator; others ignore it).
    async fn collect_account(
        &self,
        target: &AccountTarget,
        region: &str,
        endpoint_url: Option<&str>,
    ) -> AccountCollection;

    /// Global post-collection edge inference over all of this run's resources.
    fn infer_edges(&self, _resources: &[CanonicalResource]) -> Vec<Edge> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType, ResourceState};
    use crate::scope::AccountTarget;

    struct Stub;
    #[async_trait::async_trait]
    impl CloudProvider for Stub {
        fn id(&self) -> &str {
            "stub"
        }
        async fn collect_account(
            &self,
            target: &AccountTarget,
            region: &str,
            _e: Option<&str>,
        ) -> AccountCollection {
            AccountCollection {
                collector_results: vec![],
                resources: vec![CanonicalResource {
                    canonical_type: CanonicalType::ObjectStorage,
                    provider: "stub".into(),
                    native_id: format!("r-{}", target.account_id),
                    account_id: target.account_id.clone(),
                    region: region.into(),
                    name: "r".into(),
                    properties: serde_json::json!({}),
                    snapshot_id: String::new(),
                    state: ResourceState::Active,
                    discovered_at: String::new(),
                }],
                edges: vec![],
                failed: false,
            }
        }
        fn infer_edges(&self, resources: &[CanonicalResource]) -> Vec<Edge> {
            resources
                .iter()
                .map(|r| Edge {
                    from_native_id: "x".into(),
                    to_native_id: r.native_id.clone(),
                    edge_type: EdgeType::Contains,
                })
                .collect()
        }
    }

    #[tokio::test]
    async fn provider_collects_and_infers() {
        let p = Stub;
        assert_eq!(p.id(), "stub");
        let target = AccountTarget {
            account_id: "a1".into(),
            name: "n".into(),
            org_path: "/root".into(),
            credential_strategy: crate::scope::CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "us-east-1", None).await;
        assert_eq!(c.resources.len(), 1);
        assert_eq!(c.resources[0].native_id, "r-a1");
        let edges = p.infer_edges(&c.resources);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].to_native_id, "r-a1");
    }
}
