use aws_config::SdkConfig;

use crate::model::{OrgNode, OrgNodeKind};
use crate::scope::{AccountTarget, CredentialStrategy, ScopeError, ScopeResolution, ScopeResolver};

pub const DEFAULT_DISCOVERY_ROLE: &str = "ParallaxDiscoveryRole";

pub struct AwsScopeResolver {
    config: SdkConfig,
    discovery_role: String,
}

impl AwsScopeResolver {
    pub fn new(config: SdkConfig, discovery_role: impl Into<String>) -> Self {
        Self {
            config,
            discovery_role: discovery_role.into(),
        }
    }
}

/// Pure mapping: (caller account, [(account_id, name)]) -> targets.
/// The caller's own account uses ambient credentials; members get AssumeRole.
pub fn build_targets(
    caller_account: &str,
    accounts: Vec<(String, String)>,
    discovery_role: &str,
) -> Vec<AccountTarget> {
    accounts
        .into_iter()
        .map(|(account_id, name)| {
            let credential_strategy = if account_id == caller_account {
                CredentialStrategy::Ambient
            } else {
                CredentialStrategy::AssumeRole {
                    role_arn: format!("arn:aws:iam::{account_id}:role/{discovery_role}"),
                }
            };
            AccountTarget {
                account_id,
                name,
                org_path: "/root".into(),
                credential_strategy,
            }
        })
        .collect()
}

/// True when the error means the caller simply isn't (usable as) an
/// Organizations management account — the cue for single-account mode.
fn is_org_unavailable(
    e: &aws_sdk_organizations::error::SdkError<
        aws_sdk_organizations::operation::list_accounts::ListAccountsError,
    >,
) -> bool {
    match e {
        aws_sdk_organizations::error::SdkError::ServiceError(se) => {
            let err = se.err();
            err.is_access_denied_exception() || err.is_aws_organizations_not_in_use_exception()
        }
        _ => false,
    }
}

#[async_trait::async_trait]
impl ScopeResolver for AwsScopeResolver {
    async fn resolve(&self) -> Result<ScopeResolution, ScopeError> {
        let sts = aws_sdk_sts::Client::new(&self.config);
        let ident = sts
            .get_caller_identity()
            .send()
            .await
            .map_err(|e| ScopeError::Provider(e.to_string()))?;
        let caller_account = ident
            .account()
            .ok_or_else(|| ScopeError::Provider("STS returned no account id".into()))?
            .to_string();

        let org_client = aws_sdk_organizations::Client::new(&self.config);

        // Try to fetch the Organization root via describe_organization.
        // On failure (single-account mode / no org), we skip org nodes.
        let org_root: Option<(String, String)> = match org_client
            .describe_organization()
            .send()
            .await
        {
            Ok(resp) => resp.organization().and_then(|o| {
                o.id().map(|id| {
                    let name = o
                        .master_account_email()
                        .unwrap_or("organization")
                        .to_string();
                    (id.to_string(), name)
                })
            }),
            Err(e) => {
                tracing::info!(error = %e, "describe_organization failed; no Organization node");
                None
            }
        };

        let mut accounts: Vec<(String, String)> = Vec::new();
        let mut next: Option<String> = None;
        let mut in_org_mode = false;
        loop {
            let resp = org_client
                .list_accounts()
                .set_next_token(next.clone())
                .send()
                .await;
            match resp {
                Ok(page) => {
                    in_org_mode = true;
                    for a in page.accounts() {
                        // Skip suspended/pending accounts: role assumption
                        // would fail at collection time anyway.
                        let active = a
                            .status()
                            .map(|s| {
                                matches!(s, aws_sdk_organizations::types::AccountStatus::Active)
                            })
                            .unwrap_or(true);
                        if !active {
                            continue;
                        }
                        if let Some(id) = a.id() {
                            accounts.push((id.to_string(), a.name().unwrap_or(id).to_string()));
                        }
                    }
                    next = page.next_token().map(str::to_owned);
                    if next.is_none() {
                        break;
                    }
                }
                // Only "not in an org" / "no permission" degrade to
                // single-account mode; transient failures must surface, not
                // silently shrink a 200-account estate to 1.
                Err(e) if is_org_unavailable(&e) => {
                    tracing::info!(error = %e, "Organizations unavailable; single-account mode");
                    accounts.clear();
                    break;
                }
                Err(e) => return Err(ScopeError::Provider(e.to_string())),
            }
        }

        if accounts.is_empty() {
            accounts.push((caller_account.clone(), "current-account".into()));
        }

        // Build org nodes. In single-account mode (no org), emit only a
        // CloudAccount node (parent None). In org mode, emit Organization root
        // + one CloudAccount per active account (parent = org root id).
        // OU-tree walking is intentionally deferred (M3+); all accounts are
        // parented directly to the root and org_path stays "/root".
        let mut org_nodes: Vec<OrgNode> = Vec::new();
        if in_org_mode {
            if let Some((org_id, org_name)) = &org_root {
                org_nodes.push(OrgNode {
                    kind: OrgNodeKind::Organization,
                    native_id: org_id.clone(),
                    name: org_name.clone(),
                    parent_native_id: None,
                });
                for (account_id, account_name) in &accounts {
                    org_nodes.push(OrgNode {
                        kind: OrgNodeKind::CloudAccount,
                        native_id: account_id.clone(),
                        name: account_name.clone(),
                        parent_native_id: Some(org_id.clone()),
                    });
                }
            } else {
                // list_accounts succeeded but describe_organization failed —
                // still emit CloudAccount nodes, parent None.
                for (account_id, account_name) in &accounts {
                    org_nodes.push(OrgNode {
                        kind: OrgNodeKind::CloudAccount,
                        native_id: account_id.clone(),
                        name: account_name.clone(),
                        parent_native_id: None,
                    });
                }
            }
        } else {
            // Single-account mode: one CloudAccount node, no parent.
            for (account_id, account_name) in &accounts {
                org_nodes.push(OrgNode {
                    kind: OrgNodeKind::CloudAccount,
                    native_id: account_id.clone(),
                    name: account_name.clone(),
                    parent_native_id: None,
                });
            }
        }

        Ok(ScopeResolution::capped_from_with_org(
            build_targets(&caller_account, accounts, &self.discovery_role),
            org_nodes,
            crate::scope::max_accounts(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::CredentialStrategy;

    #[test]
    fn member_accounts_get_assume_role_strategy() {
        let targets = build_targets(
            "111111111111",
            vec![
                ("111111111111".into(), "management".into()),
                ("222222222222".into(), "prod".into()),
            ],
            "ParallaxDiscoveryRole",
        );
        assert_eq!(targets[0].credential_strategy, CredentialStrategy::Ambient);
        match &targets[1].credential_strategy {
            CredentialStrategy::AssumeRole { role_arn } => {
                assert_eq!(
                    role_arn,
                    "arn:aws:iam::222222222222:role/ParallaxDiscoveryRole"
                );
            }
            other => panic!("expected AssumeRole, got {other:?}"),
        }
    }

    #[test]
    fn org_targets_uncapped_by_default() {
        let accounts: Vec<(String, String)> = (0..30)
            .map(|i| (format!("{i:012}"), format!("a{i}")))
            .collect();
        let targets = build_targets("000000000000", accounts, "ParallaxDiscoveryRole");
        let res = crate::scope::ScopeResolution::capped_from(targets, crate::scope::max_accounts());
        assert_eq!(res.accounts.len(), 30);
        assert_eq!(res.total_discovered, 30);
        assert!(!res.capped);
    }
}
