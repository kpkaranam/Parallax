pub mod client;
pub mod edges;
pub mod mapping;

use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::provider::{AccountCollection, CloudProvider};
use crate::discovery::CollectorResult;
use crate::model::{CanonicalResource, Edge};
use crate::scope::AccountTarget;
use client::AzureApi;

pub struct AzureProvider {
    api: Arc<dyn AzureApi>,
}

impl AzureProvider {
    pub fn new(api: Arc<dyn AzureApi>) -> Self {
        Self { api }
    }
}

#[async_trait]
impl CloudProvider for AzureProvider {
    fn id(&self) -> &str {
        "azure"
    }

    async fn collect_account(
        &self,
        target: &AccountTarget,
        _region: &str,
        _endpoint_url: Option<&str>,
    ) -> AccountCollection {
        match self.api.query_resources(&target.account_id).await {
            Ok(rows) => {
                let resources: Vec<CanonicalResource> = rows
                    .iter()
                    .filter_map(|row| mapping::map_resource(row, &target.account_id))
                    .collect();
                AccountCollection {
                    collector_results: vec![CollectorResult {
                        account_id: target.account_id.clone(),
                        collector: "resource_graph".into(),
                        resources: resources.len(),
                        edges: 0,
                        error: None,
                        error_kind: None,
                    }],
                    resources,
                    edges: Vec::new(),
                    failed: false,
                }
            }
            Err(e) => AccountCollection {
                collector_results: vec![CollectorResult {
                    account_id: target.account_id.clone(),
                    collector: "resource_graph".into(),
                    resources: 0,
                    edges: 0,
                    error_kind: Some(e.kind_str().to_owned()),
                    error: Some(e.to_string()),
                }],
                resources: Vec::new(),
                edges: Vec::new(),
                failed: true,
            },
        }
    }

    fn infer_edges(&self, resources: &[CanonicalResource]) -> Vec<Edge> {
        edges::infer_azure_edges(resources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::CredentialStrategy;

    struct FakeApi(Vec<serde_json::Value>);
    #[async_trait]
    impl AzureApi for FakeApi {
        async fn query_resources(
            &self,
            _subscription_id: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(self.0.clone())
        }
        async fn list_subscriptions(
            &self,
            _scope: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(vec!["sub-1".into()])
        }
    }

    #[tokio::test]
    async fn collect_account_maps_rows() {
        let api = Arc::new(FakeApi(vec![
            serde_json::json!({ "id": "/subscriptions/sub-1/.../storageAccounts/sa1", "name": "sa1", "type": "Microsoft.Storage/storageAccounts", "location": "eastus" }),
            serde_json::json!({ "id": "/x/y", "name": "y", "type": "Microsoft.Foo/bars" }),
        ]));
        let p = AzureProvider::new(api);
        let target = AccountTarget {
            account_id: "sub-1".into(),
            name: "s".into(),
            org_path: "".into(),
            credential_strategy: CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "global", None).await;
        assert_eq!(c.resources.len(), 1); // unmapped skipped
        assert_eq!(c.resources[0].provider, "azure");
        assert_eq!(c.collector_results[0].collector, "resource_graph");
        assert!(!c.failed);
    }
}
