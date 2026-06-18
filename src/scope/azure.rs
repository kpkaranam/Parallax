use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::providers::azure::client::AzureApi;
use crate::scope::{AccountTarget, CredentialStrategy, ScopeError, ScopeResolution, ScopeResolver};

/// Resolves an Azure root scope (`subscriptions/{id}` | `managementGroups/{id}` | empty)
/// into subscription AccountTargets via Azure Resource Graph / ARM.
pub struct AzureScopeResolver {
    api: Arc<dyn AzureApi>,
    root: String,
}

impl AzureScopeResolver {
    pub fn new(api: Arc<dyn AzureApi>, root: String) -> Self {
        Self { api, root }
    }
}

#[async_trait]
impl ScopeResolver for AzureScopeResolver {
    async fn resolve(&self) -> Result<ScopeResolution, ScopeError> {
        let subscription_ids = self
            .api
            .list_subscriptions(&self.root)
            .await
            .map_err(|e| ScopeError::Provider(e.to_string()))?;
        let accounts: Vec<AccountTarget> = subscription_ids
            .into_iter()
            .map(|sid| AccountTarget {
                account_id: sid.clone(),
                name: sid,
                org_path: self.root.clone(),
                credential_strategy: CredentialStrategy::Ambient,
            })
            .collect();
        Ok(ScopeResolution::capped_from(
            accounts,
            crate::scope::max_accounts(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<String>);
    #[async_trait::async_trait]
    impl AzureApi for Fake {
        async fn query_resources(
            &self,
            _s: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![])
        }
        async fn list_subscriptions(
            &self,
            _s: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(self.0.clone())
        }
    }

    #[tokio::test]
    async fn resolves_subscriptions_as_accounts_uncapped_by_default() {
        let many: Vec<String> = (0..15).map(|i| format!("sub-{i}")).collect();
        let r = AzureScopeResolver::new(Arc::new(Fake(many)), "managementGroups/mg1".into());
        let res = r.resolve().await.unwrap();
        assert_eq!(res.total_discovered, 15);
        assert!(!res.capped); // unlimited by default
        assert_eq!(res.accounts.len(), 15);
        assert_eq!(
            res.accounts[0].credential_strategy,
            CredentialStrategy::Ambient
        );
    }
}
