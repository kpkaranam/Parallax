use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::providers::gcp::client::GcpApi;
use crate::scope::{AccountTarget, CredentialStrategy, ScopeError, ScopeResolution, ScopeResolver};

/// Resolves a GCP root scope ("organizations/{id}" | "folders/{id}" | "projects/{id}")
/// into project AccountTargets via Cloud Resource Manager.
pub struct GcpScopeResolver {
    api: Arc<dyn GcpApi>,
    root: String,
}

impl GcpScopeResolver {
    pub fn new(api: Arc<dyn GcpApi>, root: String) -> Self {
        Self { api, root }
    }
}

#[async_trait]
impl ScopeResolver for GcpScopeResolver {
    async fn resolve(&self) -> Result<ScopeResolution, ScopeError> {
        let project_ids = self
            .api
            .list_projects(&self.root)
            .await
            .map_err(|e| ScopeError::Provider(e.to_string()))?;
        let accounts: Vec<AccountTarget> = project_ids
            .into_iter()
            .map(|pid| AccountTarget {
                account_id: pid.clone(),
                name: pid,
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
    use crate::discovery::providers::gcp::client::GcpApi;

    struct Fake(Vec<String>);
    #[async_trait::async_trait]
    impl GcpApi for Fake {
        async fn search_all_resources(
            &self,
            _s: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![])
        }
        async fn list_projects(
            &self,
            _s: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(self.0.clone())
        }
        async fn list_resource_data(
            &self,
            _s: &str,
            _t: &[&str],
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn resolves_projects_as_accounts_uncapped_by_default() {
        let many: Vec<String> = (0..15).map(|i| format!("proj-{i}")).collect();
        let r = GcpScopeResolver::new(std::sync::Arc::new(Fake(many)), "organizations/42".into());
        let res = r.resolve().await.unwrap();
        assert_eq!(res.total_discovered, 15);
        assert!(!res.capped); // unlimited by default
        assert_eq!(res.accounts.len(), 15);
        assert_eq!(
            res.accounts[0].credential_strategy,
            crate::scope::CredentialStrategy::Ambient
        );
    }
}
