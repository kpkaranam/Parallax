use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::providers::oci::client::OciApi;
use crate::scope::{AccountTarget, CredentialStrategy, ScopeError, ScopeResolution, ScopeResolver};

/// Resolves an OCI root (tenancy or compartment OCID) into compartment AccountTargets.
pub struct OciScopeResolver {
    api: Arc<dyn OciApi>,
    root: String,
}

impl OciScopeResolver {
    pub fn new(api: Arc<dyn OciApi>, root: String) -> Self {
        Self { api, root }
    }
}

#[async_trait]
impl ScopeResolver for OciScopeResolver {
    async fn resolve(&self) -> Result<ScopeResolution, ScopeError> {
        let compartments = self
            .api
            .list_compartments(&self.root)
            .await
            .map_err(|e| ScopeError::Provider(e.to_string()))?;
        let accounts: Vec<AccountTarget> = compartments
            .into_iter()
            .map(|cid| AccountTarget {
                account_id: cid.clone(),
                name: cid,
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
    impl OciApi for Fake {
        async fn search_resources(
            &self,
            _c: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![])
        }
        async fn list_compartments(
            &self,
            _r: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(self.0.clone())
        }
        async fn get_subnet_vcn(
            &self,
            _s: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_kms_key_id(
            &self,
            _t: &str,
            _o: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_bucket_kms_key(
            &self,
            _b: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_instance_subnet(
            &self,
            _c: &str,
            _i: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_resource_multi_az(
            &self,
            _t: &str,
            _o: &str,
        ) -> Result<Option<bool>, crate::discovery::CollectorError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn resolves_compartments_as_accounts_uncapped_by_default() {
        let many: Vec<String> = (0..15).map(|i| format!("ocid.compartment.{i}")).collect();
        let r = OciScopeResolver::new(Arc::new(Fake(many)), "ocid.tenancy".into());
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
