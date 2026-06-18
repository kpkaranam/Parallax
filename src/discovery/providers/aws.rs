use async_trait::async_trait;

use crate::discovery::provider::{AccountCollection, CloudProvider};
use crate::discovery::{edge_inference, AwsClients, Collector, CollectorResult};
use crate::model::{CanonicalResource, Edge};
use crate::scope::AccountTarget;

/// The AWS provider: the existing collectors + AwsClients + edge inference,
/// behind the CloudProvider seam. Behavior is identical to the pre-M7a engine.
pub struct AwsProvider {
    collectors: Vec<Box<dyn Collector>>,
}

impl AwsProvider {
    pub fn new(collectors: Vec<Box<dyn Collector>>) -> Self {
        Self { collectors }
    }
    /// Construct with the standard collector set.
    pub fn default_aws() -> Self {
        Self::new(crate::discovery::collectors::default_collectors())
    }
}

#[async_trait]
impl CloudProvider for AwsProvider {
    fn id(&self) -> &str {
        "aws"
    }

    async fn collect_account(
        &self,
        account: &AccountTarget,
        region: &str,
        endpoint_url: Option<&str>,
    ) -> AccountCollection {
        let clients = AwsClients::for_account(account, region, endpoint_url).await;
        let futs: Vec<_> = self
            .collectors
            .iter()
            .map(|c| {
                let clients_ref = &clients;
                async move {
                    let res = c.collect(clients_ref, account, region).await;
                    (c.name(), res)
                }
            })
            .collect();
        let results = futures::future::join_all(futs).await;

        let mut collector_results = Vec::new();
        let mut resources = Vec::new();
        let mut edges = Vec::new();
        let mut failed = false;
        for (name, res) in results {
            match res {
                Ok(out) => {
                    collector_results.push(CollectorResult {
                        account_id: account.account_id.clone(),
                        collector: name.into(),
                        resources: out.resources.len(),
                        edges: out.edges.len(),
                        error: None,
                        error_kind: None,
                    });
                    resources.extend(out.resources);
                    edges.extend(out.edges);
                }
                Err(e) => {
                    failed = true;
                    collector_results.push(CollectorResult {
                        account_id: account.account_id.clone(),
                        collector: name.into(),
                        resources: 0,
                        edges: 0,
                        error_kind: Some(e.kind_str().to_owned()),
                        error: Some(e.to_string()),
                    });
                }
            }
        }
        AccountCollection {
            collector_results,
            resources,
            edges,
            failed,
        }
    }

    fn infer_edges(&self, resources: &[CanonicalResource]) -> Vec<Edge> {
        edge_inference::infer_edges(resources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::{Collector, CollectorError, CollectorOutput};
    use crate::model::{CanonicalResource, CanonicalType, ResourceState};
    use crate::scope::{AccountTarget, CredentialStrategy};

    struct One;
    #[async_trait::async_trait]
    impl Collector for One {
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
                    name: "b".into(),
                    properties: serde_json::json!({}),
                    snapshot_id: String::new(),
                    state: ResourceState::Active,
                    discovered_at: String::new(),
                }],
                edges: vec![],
            })
        }
    }
    struct Boom;
    #[async_trait::async_trait]
    impl Collector for Boom {
        fn name(&self) -> &'static str {
            "boom"
        }
        async fn collect(
            &self,
            _c: &AwsClients,
            _a: &AccountTarget,
            _r: &str,
        ) -> Result<CollectorOutput, CollectorError> {
            Err(CollectorError::AccessDenied("nope".into()))
        }
    }

    fn target() -> AccountTarget {
        AccountTarget {
            account_id: "111111111111".into(),
            name: "t".into(),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        }
    }

    #[tokio::test]
    async fn collects_resources_and_records_results() {
        let p = AwsProvider::new(vec![Box::new(One)]);
        let c = p.collect_account(&target(), "us-east-1", None).await;
        assert_eq!(c.resources.len(), 1);
        assert!(!c.failed);
        assert_eq!(c.collector_results.len(), 1);
        assert_eq!(c.collector_results[0].collector, "one");
        assert!(c.collector_results[0].error.is_none());
    }

    #[tokio::test]
    async fn a_failing_collector_marks_failed_and_records_error_kind() {
        let p = AwsProvider::new(vec![Box::new(Boom)]);
        let c = p.collect_account(&target(), "us-east-1", None).await;
        assert!(c.failed);
        assert_eq!(
            c.collector_results[0].error_kind.as_deref(),
            Some("access_denied")
        );
        assert!(c.resources.is_empty());
    }

    #[test]
    fn id_is_aws() {
        assert_eq!(AwsProvider::new(vec![]).id(), "aws");
    }
}
