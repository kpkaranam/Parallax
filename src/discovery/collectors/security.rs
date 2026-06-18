use aws_sdk_iam::error::ProvideErrorMetadata as _;
use aws_sdk_iam::types::Role;
use aws_sdk_kms::types::KeyMetadata;
use aws_sdk_secretsmanager::types::SecretListEntry;
use aws_sdk_wafv2::types::WebAcl;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct SecurityCollector;

/// Maximum number of IAM roles for which policy documents are fetched per
/// account. IAM policy fan-out is expensive (multiple API calls per role);
/// beyond this cap we emit the role node but skip policy_documents and emit a
/// warning.
const MAX_ROLE_POLICY_FETCH: usize = 20;

// ---------------------------------------------------------------------------
// URL decoding helper
// Percent-decodes a string (e.g. IAM returns assume-role policy as %7B…%7D).
// Uses the `urlencoding` crate which is already in the dependency tree via
// AWS SDK transitive dependencies. We add it as a direct dep for clarity.
// ---------------------------------------------------------------------------

/// Percent-decodes `s`. On any error returns `s` unchanged.
pub(crate) fn url_decode(s: &str) -> String {
    urlencoding::decode(s)
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| s.to_owned())
}

// ---------------------------------------------------------------------------
// IAM Role → Iam
// ---------------------------------------------------------------------------

/// Maps an IAM `Role` to an `Iam` canonical resource.
///
/// `policy_documents` is populated by `collect()` after per-role API calls;
/// here we only set path, trust_policy, and max_session.
pub fn map_role(
    role: &Role,
    policy_documents: Vec<String>,
    account_id: &str,
    region: &str,
) -> CanonicalResource {
    let arn = role.arn();
    let name = role.role_name();
    let path = role.path();
    let max_session = role.max_session_duration().unwrap_or(0);
    let trust_policy = url_decode(role.assume_role_policy_document().unwrap_or_default());

    resource(
        CanonicalType::Iam,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "path": path,
            "trust_policy": trust_policy,
            "max_session": max_session,
            "policy_documents": policy_documents,
        }),
    )
}

// ---------------------------------------------------------------------------
// SecretsManager Secret → SecretsManager
// ---------------------------------------------------------------------------

/// Maps a `SecretListEntry` to a `SecretsManager` canonical resource.
pub fn map_secret(secret: &SecretListEntry, account_id: &str, region: &str) -> CanonicalResource {
    let arn = secret.arn().unwrap_or_default();
    let name = secret.name().unwrap_or(arn);
    let rotation_enabled = secret.rotation_enabled().unwrap_or(false);
    let kms_key_id = secret.kms_key_id().unwrap_or_default();

    resource(
        CanonicalType::SecretsManager,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "rotation_enabled": rotation_enabled,
            "kms_key_id": kms_key_id,
        }),
    )
}

// ---------------------------------------------------------------------------
// KMS Key → KeyManagement
// ---------------------------------------------------------------------------

/// Maps KMS `KeyMetadata` to a `KeyManagement` canonical resource.
pub fn map_key(meta: &KeyMetadata, account_id: &str, region: &str) -> CanonicalResource {
    let arn = meta.arn().unwrap_or_default();
    let key_id = meta.key_id();
    let enabled = meta.enabled();
    let key_state = meta.key_state().map(|s| s.as_str()).unwrap_or_default();
    let description = meta.description().unwrap_or_default();

    resource(
        CanonicalType::KeyManagement,
        arn,
        key_id,
        account_id,
        region,
        serde_json::json!({
            "enabled": enabled,
            "key_state": key_state,
            "description": description,
        }),
    )
}

// ---------------------------------------------------------------------------
// WAFv2 Web ACL → Waf
// ---------------------------------------------------------------------------

/// Maps a WAFv2 `WebAcl` (from `list_web_acls`) to a `Waf` canonical resource.
///
/// `scope_str` is "REGIONAL" or "CLOUDFRONT".
/// `protects_arns` is the list of resource ARNs from `list_resources_for_web_acl`
/// (REGIONAL only; empty for CLOUDFRONT or when the call fails/is skipped).
///
/// Edges:
/// - acl →PROTECTS→ each resource arn in `protects_arns`
pub fn map_web_acl(
    acl: &WebAcl,
    scope_str: &str,
    protects_arns: Vec<String>,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Vec<Edge>) {
    let arn = acl.arn();
    let name = acl.name();
    let rule_count = acl.rules().len() as i64;

    let r = resource(
        CanonicalType::Waf,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "scope": scope_str,
            "rule_count": rule_count,
        }),
    );

    let edges: Vec<Edge> = protects_arns
        .into_iter()
        .filter(|ra| !ra.is_empty())
        .map(|ra| Edge {
            from_native_id: arn.to_owned(),
            to_native_id: ra,
            edge_type: EdgeType::Protects,
        })
        .collect();

    (r, edges)
}

// ---------------------------------------------------------------------------
// Collector impl
// ---------------------------------------------------------------------------

#[async_trait::async_trait]
impl Collector for SecurityCollector {
    fn name(&self) -> &'static str {
        "security"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        // -------------------------------------------------------------------
        // IAM: list_roles (paginated via marker)
        // Per-role policy fetch capped at MAX_ROLE_POLICY_FETCH.
        // -------------------------------------------------------------------
        let iam = clients.iam();
        let mut role_marker: Option<String> = None;
        let mut roles: Vec<Role> = Vec::new();
        loop {
            let resp = iam
                .list_roles()
                .set_marker(role_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;
            roles.extend(resp.roles().to_vec());
            if resp.is_truncated() {
                role_marker = resp.marker().map(str::to_owned);
            } else {
                break;
            }
        }

        let fetch_count = roles.len();
        if fetch_count > MAX_ROLE_POLICY_FETCH {
            tracing::warn!(
                account_id = %account.account_id,
                role_count = fetch_count,
                cap = MAX_ROLE_POLICY_FETCH,
                "IAM role count exceeds MAX_ROLE_POLICY_FETCH; policy documents will only be \
                 fetched for the first {} roles to limit API fan-out",
                MAX_ROLE_POLICY_FETCH
            );
        }

        for (idx, role) in roles.iter().enumerate() {
            let role_name = role.role_name();
            let role_arn = role.arn();

            let policy_docs: Vec<String> = if idx < MAX_ROLE_POLICY_FETCH {
                match collect_role_policies(&iam, role_name).await {
                    Ok(docs) => docs,
                    Err(e) => {
                        tracing::warn!(
                            role_arn = %role_arn,
                            error = %e,
                            "policy fetch failed for role; skipping policy_documents"
                        );
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };

            out.resources
                .push(map_role(role, policy_docs, &account.account_id, region));
        }

        // -------------------------------------------------------------------
        // SecretsManager: list_secrets (paginated via next_token)
        // -------------------------------------------------------------------
        let sm = clients.secretsmanager();
        let mut sm_token: Option<String> = None;
        loop {
            let resp = sm
                .list_secrets()
                .set_next_token(sm_token.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;
            for secret in resp.secret_list() {
                out.resources
                    .push(map_secret(secret, &account.account_id, region));
            }
            sm_token = resp.next_token().map(str::to_owned);
            if sm_token.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // KMS: list_keys (paginated via next_marker) + describe_key per key
        // -------------------------------------------------------------------
        let kms = clients.kms();
        let mut kms_marker: Option<String> = None;
        loop {
            let resp = kms
                .list_keys()
                .set_marker(kms_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for key_entry in resp.keys() {
                let key_id = key_entry.key_id().unwrap_or_default();
                match kms.describe_key().key_id(key_id).send().await {
                    Ok(desc) => {
                        if let Some(meta) = desc.key_metadata() {
                            out.resources
                                .push(map_key(meta, &account.account_id, region));
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            key_id = %key_id,
                            error = %e,
                            "describe_key failed; skipping key"
                        );
                    }
                }
            }

            kms_marker = if resp.truncated() {
                resp.next_marker().map(str::to_owned)
            } else {
                None
            };
            if kms_marker.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // WAFv2: list_web_acls REGIONAL scope (paginated via next_marker)
        // Per-ACL list_resources_for_web_acl (warn+skip on failure)
        // -------------------------------------------------------------------
        let waf = clients.wafv2();
        let mut waf_marker: Option<String> = None;
        loop {
            let mut req = waf
                .list_web_acls()
                .scope(aws_sdk_wafv2::types::Scope::Regional);
            if let Some(m) = &waf_marker {
                req = req.next_marker(m);
            }
            let resp = req.send().await.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;

            for acl_summary in resp.web_acls() {
                let acl_arn = acl_summary.arn().unwrap_or_default();
                let acl_id = acl_summary.id().unwrap_or_default();
                let acl_name = acl_summary.name().unwrap_or_default();

                // Fetch the full ACL so we can get rules.
                let acl_opt = match waf
                    .get_web_acl()
                    .name(acl_name)
                    .scope(aws_sdk_wafv2::types::Scope::Regional)
                    .id(acl_id)
                    .send()
                    .await
                {
                    Ok(r) => r.web_acl,
                    Err(e) => {
                        tracing::warn!(
                            acl_arn = %acl_arn,
                            error = %e,
                            "get_web_acl failed; skipping"
                        );
                        continue;
                    }
                };

                let Some(acl) = acl_opt else { continue };

                // list_resources_for_web_acl — REGIONAL only
                let protects_arns: Vec<String> = match waf
                    .list_resources_for_web_acl()
                    .web_acl_arn(acl_arn)
                    .send()
                    .await
                {
                    Ok(r) => r.resource_arns().to_vec(),
                    Err(e) => {
                        tracing::warn!(
                            acl_arn = %acl_arn,
                            error = %e,
                            "list_resources_for_web_acl failed; skipping PROTECTS edges"
                        );
                        Vec::new()
                    }
                };

                let (r, edges) =
                    map_web_acl(&acl, "REGIONAL", protects_arns, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(edges);
            }

            waf_marker = resp.next_marker().map(str::to_owned);
            if waf_marker.is_none() {
                break;
            }
        }

        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Helper: fetch all policy documents for a single role
// ---------------------------------------------------------------------------

/// Returns url-decoded policy document strings for both attached managed
/// policies and inline policies on `role_name`.
///
/// Errors bubble up to the caller (per-role warn+skip in collect()).
async fn collect_role_policies(
    iam: &aws_sdk_iam::Client,
    role_name: &str,
) -> Result<Vec<String>, String> {
    let mut docs: Vec<String> = Vec::new();

    // --- Attached managed policies ---
    let mut att_marker: Option<String> = None;
    loop {
        let resp = iam
            .list_attached_role_policies()
            .role_name(role_name)
            .set_marker(att_marker.clone())
            .send()
            .await
            .map_err(|e| e.to_string())?;

        for attached in resp.attached_policies() {
            let policy_arn = attached.policy_arn().unwrap_or_default();
            // get default policy version
            if let Ok(policy_resp) = iam.get_policy().policy_arn(policy_arn).send().await {
                if let Some(version_id) = policy_resp.policy().and_then(|p| p.default_version_id())
                {
                    if let Ok(version_resp) = iam
                        .get_policy_version()
                        .policy_arn(policy_arn)
                        .version_id(version_id)
                        .send()
                        .await
                    {
                        if let Some(doc) = version_resp.policy_version().and_then(|v| v.document())
                        {
                            docs.push(url_decode(doc));
                        }
                    }
                }
            }
        }

        if resp.is_truncated() {
            att_marker = resp.marker().map(str::to_owned);
        } else {
            break;
        }
    }

    // --- Inline policies ---
    let mut inline_marker: Option<String> = None;
    loop {
        let resp = iam
            .list_role_policies()
            .role_name(role_name)
            .set_marker(inline_marker.clone())
            .send()
            .await
            .map_err(|e| e.to_string())?;

        for policy_name in resp.policy_names() {
            if let Ok(policy_resp) = iam
                .get_role_policy()
                .role_name(role_name)
                .policy_name(policy_name)
                .send()
                .await
            {
                let doc = url_decode(policy_resp.policy_document());
                docs.push(doc);
            }
        }

        if resp.is_truncated() {
            inline_marker = resp.marker().map(str::to_owned);
        } else {
            break;
        }
    }

    Ok(docs)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, EdgeType};

    // -----------------------------------------------------------------------
    // url_decode tests
    // -----------------------------------------------------------------------

    #[test]
    fn url_decode_basic_percent_encoding() {
        let encoded = "%7B%22Version%22%3A%222012-10-17%22%7D";
        let decoded = url_decode(encoded);
        assert_eq!(decoded, r#"{"Version":"2012-10-17"}"#);
    }

    #[test]
    fn url_decode_plain_string_unchanged() {
        let s = "hello world";
        assert_eq!(url_decode(s), s);
    }

    #[test]
    fn url_decode_invalid_percent_sequence_returns_original() {
        // %ZZ is not valid hex; urlencoding crate returns Err, we return the
        // original string unchanged.
        let bad = "%ZZ";
        let result = url_decode(bad);
        assert_eq!(result, bad);
    }

    // -----------------------------------------------------------------------
    // map_role tests
    // -----------------------------------------------------------------------

    #[test]
    fn role_maps_basic_fields() {
        let role = aws_sdk_iam::types::Role::builder()
            .arn("arn:aws:iam::111111111111:role/MyRole")
            .role_name("MyRole")
            .path("/")
            .role_id("AROAEXAMPLE")
            .create_date(aws_sdk_iam::primitives::DateTime::from_secs(0))
            .assume_role_policy_document("%7B%22Version%22%3A%222012-10-17%22%7D")
            .max_session_duration(3600)
            .build()
            .expect("build role");

        let r = map_role(&role, vec![], "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Iam);
        assert_eq!(r.native_id, "arn:aws:iam::111111111111:role/MyRole");
        assert_eq!(r.name, "MyRole");
        assert_eq!(r.properties["path"], "/");
        assert_eq!(r.properties["trust_policy"], r#"{"Version":"2012-10-17"}"#);
        assert_eq!(r.properties["max_session"], 3600);
        let docs = r.properties["policy_documents"]
            .as_array()
            .expect("policy_documents array");
        assert!(docs.is_empty());
    }

    #[test]
    fn role_stores_policy_documents() {
        let role = aws_sdk_iam::types::Role::builder()
            .arn("arn:aws:iam::111111111111:role/PolicyRole")
            .role_name("PolicyRole")
            .path("/service-role/")
            .role_id("AROAEXAMPLE2")
            .create_date(aws_sdk_iam::primitives::DateTime::from_secs(0))
            .build()
            .expect("build role");

        let docs = vec![r#"{"Version":"2012-10-17","Statement":[]}"#.to_owned()];
        let r = map_role(&role, docs, "111111111111", "us-east-1");

        assert_eq!(r.properties["path"], "/service-role/");
        let arr = r.properties["policy_documents"]
            .as_array()
            .expect("policy_documents array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0], r#"{"Version":"2012-10-17","Statement":[]}"#);
    }

    // -----------------------------------------------------------------------
    // map_secret tests
    // -----------------------------------------------------------------------

    #[test]
    fn secret_maps_rotation_and_kms_key() {
        let secret = aws_sdk_secretsmanager::types::SecretListEntry::builder()
            .arn("arn:aws:secretsmanager:us-east-1:111111111111:secret:my-secret-ABCDEF")
            .name("my-secret")
            .rotation_enabled(true)
            .kms_key_id("arn:aws:kms:us-east-1:111111111111:key/mrk-abc123")
            .build();

        let r = map_secret(&secret, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::SecretsManager);
        assert_eq!(
            r.native_id,
            "arn:aws:secretsmanager:us-east-1:111111111111:secret:my-secret-ABCDEF"
        );
        assert_eq!(r.name, "my-secret");
        assert_eq!(r.properties["rotation_enabled"], true);
        assert_eq!(
            r.properties["kms_key_id"],
            "arn:aws:kms:us-east-1:111111111111:key/mrk-abc123"
        );
    }

    #[test]
    fn secret_maps_without_kms_key() {
        let secret = aws_sdk_secretsmanager::types::SecretListEntry::builder()
            .arn("arn:aws:secretsmanager:us-east-1:111111111111:secret:plain-ABCDEF")
            .name("plain")
            .rotation_enabled(false)
            .build();

        let r = map_secret(&secret, "111111111111", "us-east-1");
        assert_eq!(r.properties["rotation_enabled"], false);
        assert_eq!(r.properties["kms_key_id"], "");
    }

    // -----------------------------------------------------------------------
    // map_key tests
    // -----------------------------------------------------------------------

    #[test]
    fn key_maps_metadata() {
        let meta = aws_sdk_kms::types::KeyMetadata::builder()
            .aws_account_id("111111111111")
            .key_id("mrk-abc123")
            .arn("arn:aws:kms:us-east-1:111111111111:key/mrk-abc123")
            .key_state(aws_sdk_kms::types::KeyState::Enabled)
            .enabled(true)
            .description("My KMS key")
            .build()
            .expect("build key metadata");

        let r = map_key(&meta, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::KeyManagement);
        assert_eq!(
            r.native_id,
            "arn:aws:kms:us-east-1:111111111111:key/mrk-abc123"
        );
        assert_eq!(r.name, "mrk-abc123");
        assert_eq!(r.properties["enabled"], true);
        assert_eq!(r.properties["key_state"], "Enabled");
        assert_eq!(r.properties["description"], "My KMS key");
    }

    #[test]
    fn key_disabled_maps_correctly() {
        let meta = aws_sdk_kms::types::KeyMetadata::builder()
            .aws_account_id("111111111111")
            .key_id("key-disabled")
            .arn("arn:aws:kms:us-east-1:111111111111:key/key-disabled")
            .key_state(aws_sdk_kms::types::KeyState::Disabled)
            .enabled(false)
            .description("")
            .build()
            .expect("build disabled key metadata");

        let r = map_key(&meta, "111111111111", "us-east-1");
        assert_eq!(r.properties["enabled"], false);
        assert_eq!(r.properties["key_state"], "Disabled");
    }

    // -----------------------------------------------------------------------
    // map_web_acl tests
    // -----------------------------------------------------------------------

    #[test]
    fn web_acl_maps_with_protects_edges() {
        let default_action = aws_sdk_wafv2::types::DefaultAction::builder()
            .allow(aws_sdk_wafv2::types::AllowAction::builder().build())
            .build();

        let visibility_config = aws_sdk_wafv2::types::VisibilityConfig::builder()
            .sampled_requests_enabled(true)
            .cloud_watch_metrics_enabled(true)
            .metric_name("my-acl")
            .build()
            .expect("build visibility config");

        let acl = aws_sdk_wafv2::types::WebAcl::builder()
            .arn("arn:aws:wafv2:us-east-1:111111111111:regional/webacl/my-acl/abc123")
            .name("my-acl")
            .id("abc123")
            .default_action(default_action)
            .visibility_config(visibility_config)
            .build()
            .expect("build web acl");

        let protects = vec![
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/xyz"
                .to_owned(),
        ];
        let (r, edges) = map_web_acl(&acl, "REGIONAL", protects, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Waf);
        assert_eq!(
            r.native_id,
            "arn:aws:wafv2:us-east-1:111111111111:regional/webacl/my-acl/abc123"
        );
        assert_eq!(r.name, "my-acl");
        assert_eq!(r.properties["scope"], "REGIONAL");
        assert_eq!(r.properties["rule_count"], 0);

        assert_eq!(edges.len(), 1);
        assert_eq!(
            edges[0].from_native_id,
            "arn:aws:wafv2:us-east-1:111111111111:regional/webacl/my-acl/abc123"
        );
        assert_eq!(
            edges[0].to_native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/xyz"
        );
        assert_eq!(edges[0].edge_type, EdgeType::Protects);
    }

    #[test]
    fn web_acl_with_no_protected_resources_emits_no_edges() {
        let default_action = aws_sdk_wafv2::types::DefaultAction::builder()
            .allow(aws_sdk_wafv2::types::AllowAction::builder().build())
            .build();

        let visibility_config = aws_sdk_wafv2::types::VisibilityConfig::builder()
            .sampled_requests_enabled(false)
            .cloud_watch_metrics_enabled(false)
            .metric_name("empty-acl")
            .build()
            .expect("build visibility config");

        let acl = aws_sdk_wafv2::types::WebAcl::builder()
            .arn("arn:aws:wafv2:us-east-1:111111111111:regional/webacl/empty-acl/def456")
            .name("empty-acl")
            .id("def456")
            .default_action(default_action)
            .visibility_config(visibility_config)
            .build()
            .expect("build empty web acl");

        let (_, edges) = map_web_acl(&acl, "REGIONAL", vec![], "111111111111", "us-east-1");
        assert!(
            edges.is_empty(),
            "no PROTECTS edges when no protected resources"
        );
    }
}
