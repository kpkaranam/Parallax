pub mod aws;
pub mod azure;
pub mod gcp;
pub mod oci;

use serde::{Deserialize, Serialize};

use crate::model::OrgNode;

/// Account limit applied during scope resolution. OSS default is UNLIMITED;
/// set `PARALLAX_MAX_ACCOUNTS` to a positive integer to self-limit.
pub fn max_accounts() -> usize {
    std::env::var("PARALLAX_MAX_ACCOUNTS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(usize::MAX)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CredentialStrategy {
    /// Use the ambient credential chain directly.
    Ambient,
    /// Assume a role in the target account (Organizations member).
    AssumeRole { role_arn: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountTarget {
    pub account_id: String,
    pub name: String,
    pub org_path: String,
    pub credential_strategy: CredentialStrategy,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScopeResolution {
    pub accounts: Vec<AccountTarget>,
    pub total_discovered: usize,
    pub capped: bool,
    /// Org hierarchy nodes discovered during resolution (Organization / OrgUnit / CloudAccount).
    /// Empty when running in single-account mode or when Organizations is unavailable.
    #[serde(default)]
    pub org_nodes: Vec<OrgNode>,
}

impl ScopeResolution {
    pub fn capped_from(mut accounts: Vec<AccountTarget>, limit: usize) -> Self {
        let total_discovered = accounts.len();
        let capped = total_discovered > limit;
        accounts.truncate(limit);
        Self {
            accounts,
            total_discovered,
            capped,
            org_nodes: Vec::new(),
        }
    }

    /// Like `capped_from` but also carries org hierarchy nodes.
    pub fn capped_from_with_org(
        mut accounts: Vec<AccountTarget>,
        org_nodes: Vec<OrgNode>,
        limit: usize,
    ) -> Self {
        let total_discovered = accounts.len();
        let capped = total_discovered > limit;
        accounts.truncate(limit);
        Self {
            accounts,
            total_discovered,
            capped,
            org_nodes,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ScopeError {
    #[error("scope resolution failed: {0}")]
    Provider(String),
}

#[async_trait::async_trait]
pub trait ScopeResolver: Send + Sync {
    async fn resolve(&self) -> Result<ScopeResolution, ScopeError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: usize) -> AccountTarget {
        AccountTarget {
            account_id: format!("{id:012}"),
            name: format!("acct-{id}"),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        }
    }

    #[test]
    fn cap_is_explicit_and_preserves_total() {
        let all: Vec<AccountTarget> = (0..25).map(target).collect();
        let res = ScopeResolution::capped_from(all, 10);
        assert_eq!(res.accounts.len(), 10);
        assert_eq!(res.total_discovered, 25);
        assert!(res.capped);
    }

    #[test]
    fn under_cap_is_not_capped() {
        let all: Vec<AccountTarget> = (0..3).map(target).collect();
        let res = ScopeResolution::capped_from(all, 10);
        assert_eq!(res.accounts.len(), 3);
        assert_eq!(res.total_discovered, 3);
        assert!(!res.capped);
    }

    #[test]
    fn unlimited_by_default() {
        // Default (no PARALLAX_MAX_ACCOUNTS set) is unlimited.
        assert_eq!(max_accounts(), usize::MAX);
        let all: Vec<AccountTarget> = (0..25).map(target).collect();
        let res = ScopeResolution::capped_from(all, usize::MAX);
        assert_eq!(res.accounts.len(), 25);
        assert_eq!(res.total_discovered, 25);
        assert!(!res.capped);
    }
}
