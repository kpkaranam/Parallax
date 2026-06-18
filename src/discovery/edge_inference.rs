//! Post-collection edge inference pass.
//!
//! `infer_edges` is a pure function that accepts the full slice of discovered
//! `CanonicalResource`s and returns additional `Edge`s derived from relationships
//! encoded in properties (IAM policies, trust policies, KMS references, CDN origins,
//! DNS targets, and environment variables).
//!
//! No AWS calls are made here — all information comes from the collected properties.
//!
//! # Known limitations
//! - Redshift native_ids may be namespace ARNs (e.g. `arn:aws:redshift:…:namespace:…`).
//!   IAM policy Resource fields typically reference cluster-format ARNs
//!   (`arn:aws:redshift:…:cluster:…`), which won't match the namespace ARN in the
//!   graph. This is a known gap; tracking ticket: M3.
//! - Region/account-position ARN wildcards (e.g. `arn:aws:s3:*:*:bucket`) are not
//!   matched; the inference is conservative and will under-match such patterns.
//! - Broad prefix wildcards like `"arn:aws*"` behave like `Resource:"*"` in disguise
//!   and may produce wide fan-out including self-edges if not already filtered upstream.
//! - Cross-account same-named SQS queues may collapse in the queue-by-name map; only
//!   one queue per name is retained during env-var matching.
//! - Missing `Effect` field defaults differ between identity policies (skip/no edge)
//!   and trust policies (treat as Allow) — this deliberately matches AWS evaluation
//!   semantics for each policy type.

use std::collections::{HashMap, HashSet};

use tracing::warn;

use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};

// ---------------------------------------------------------------------------
// Public entry point
// ---------------------------------------------------------------------------

/// Derive additional edges from collected resource properties.
///
/// Composes six independent inference rules:
/// 1. `iam_action_edges` — READS_FROM / WRITES_TO from IAM policy documents
/// 2. `assumes_edges` — ASSUMES from trust policies and Lambda role bindings
/// 3. `encrypts_with_edges` — ENCRYPTS_WITH from kms_key_id properties
/// 4. `cdn_origin_edges` — ROUTES_TO from CDN origin domain names
/// 5. `dns_target_edges` — ROUTES_TO from DNS record targets
/// 6. `env_var_reference_edges` — WRITES_TO from Lambda environment variable values
pub fn infer_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    let mut edges = Vec::new();
    edges.extend(iam_action_edges(resources));
    edges.extend(assumes_edges(resources));
    edges.extend(encrypts_with_edges(resources));
    edges.extend(cdn_origin_edges(resources));
    edges.extend(dns_target_edges(resources));
    edges.extend(env_var_reference_edges(resources));
    edges
}

// ---------------------------------------------------------------------------
// Rule 1: iam_action_edges
// ---------------------------------------------------------------------------

/// Read-ish action prefixes (case-insensitive prefix match).
const READ_PREFIXES: &[&str] = &[
    "s3:get",
    "s3:list",
    "dynamodb:getitem",
    "dynamodb:query",
    "dynamodb:scan",
    "sqs:receivemessage",
    "rds-db:connect",
];

/// Write-ish action prefixes (case-insensitive prefix match).
const WRITE_PREFIXES: &[&str] = &[
    "s3:put",
    "s3:delete",
    "dynamodb:putitem",
    "dynamodb:updateitem",
    "dynamodb:deleteitem",
    "dynamodb:batchwrite",
    "sqs:sendmessage",
    "sns:publish",
];

/// Bare-service wildcard prefixes like `"s3:*"` count as BOTH read and write.
const SERVICE_WILDCARD_PREFIXES: &[&str] = &["s3:", "dynamodb:", "sqs:", "sns:", "rds-db:"];

fn is_read_action(action: &str) -> bool {
    let lower = action.to_ascii_lowercase();
    // Bare `"*"` grants everything — counts as both read and write.
    if lower == "*" {
        return true;
    }
    // Bare service wildcard counts as read
    if lower.ends_with(':') || lower.ends_with(":*") {
        let svc_lower = lower.trim_end_matches('*');
        if SERVICE_WILDCARD_PREFIXES.contains(&svc_lower) {
            return true;
        }
    }
    READ_PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn is_write_action(action: &str) -> bool {
    let lower = action.to_ascii_lowercase();
    // Bare `"*"` grants everything — counts as both read and write.
    if lower == "*" {
        return true;
    }
    // Bare service wildcard counts as write
    if lower.ends_with(':') || lower.ends_with(":*") {
        let svc_lower = lower.trim_end_matches('*');
        if SERVICE_WILDCARD_PREFIXES.contains(&svc_lower) {
            return true;
        }
    }
    WRITE_PREFIXES.iter().any(|p| lower.starts_with(p))
}

/// Returns whether `policy_resource` (from the IAM policy) matches `native_id`
/// (a discovered resource's native_id). The policy resource may:
/// - be `"*"` (global wildcard) — NOT matched; callers filter this out.
/// - end with `/*` or `*` — treated as a prefix: `arn:aws:s3:::bucket/*` matches
///   `arn:aws:s3:::bucket`.
/// - be an exact match.
fn arn_matches(policy_resource: &str, native_id: &str) -> bool {
    if policy_resource == "*" {
        return false;
    }
    if policy_resource == native_id {
        return true;
    }
    // Trailing `/*` — strip and compare prefix.
    // Also handles key-prefix patterns like `arn:aws:s3:::bucket/uploads/*`:
    // after stripping `/*` we get `arn:aws:s3:::bucket/uploads`; if that does
    // not equal native_id we also try the bucket head (everything before the
    // first `/`) so that `arn:aws:s3:::bucket/uploads/*` matches the bucket
    // native_id `arn:aws:s3:::bucket`.
    if let Some(prefix) = policy_resource.strip_suffix("/*") {
        if native_id == prefix || native_id.starts_with(&format!("{prefix}/")) {
            return true;
        }
        // Key-prefix: bucket head match
        if let Some((head, _)) = prefix.split_once('/') {
            if head == native_id {
                return true;
            }
        }
        return false;
    }
    // Trailing `*` — strip and compare prefix
    if let Some(prefix) = policy_resource.strip_suffix('*') {
        return native_id.starts_with(prefix);
    }
    // Non-wildcard pattern containing `/`: bucket-head match for patterns like
    // `arn:aws:s3:::bucket/uploads` (no trailing wildcard).
    if let Some((head, _)) = policy_resource.split_once('/') {
        if head == native_id {
            return true;
        }
    }
    false
}

/// Build a set of all discovered native_ids for fast existence checks.
fn native_id_set(resources: &[CanonicalResource]) -> HashSet<&str> {
    resources.iter().map(|r| r.native_id.as_str()).collect()
}

/// Normalise the `Statement` field of an IAM policy document.
///
/// The IAM JSON format allows `"Statement"` to be either an array of objects
/// (the common case) or a single object (legal per the IAM docs but less
/// common).  This helper returns a uniform `Vec<&Value>` so callers don't
/// have to handle both shapes.
fn statements(policy: &serde_json::Value) -> Vec<&serde_json::Value> {
    match policy.get("Statement") {
        Some(serde_json::Value::Array(a)) => a.iter().collect(),
        Some(obj @ serde_json::Value::Object(_)) => vec![obj],
        _ => Vec::new(),
    }
}

fn iam_action_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    let all_native_ids = native_id_set(resources);
    let mut edges = Vec::new();

    let iam_roles: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Iam)
        .collect();

    for role in iam_roles {
        let role_arn = &role.native_id;

        let docs = match role
            .properties
            .get("policy_documents")
            .and_then(|v| v.as_array())
        {
            Some(arr) => arr,
            None => continue,
        };

        for doc_val in docs {
            let doc_str = match doc_val.as_str() {
                Some(s) => s,
                None => continue,
            };

            let policy: serde_json::Value = match serde_json::from_str(doc_str) {
                Ok(v) => v,
                Err(e) => {
                    warn!(
                        role_arn = %role_arn,
                        error = %e,
                        "malformed policy_document JSON; skipping"
                    );
                    continue;
                }
            };

            let stmts = statements(&policy);
            if stmts.is_empty() {
                continue;
            }

            for stmt in stmts {
                // Only Allow statements
                let effect = stmt.get("Effect").and_then(|e| e.as_str()).unwrap_or("");
                if !effect.eq_ignore_ascii_case("Allow") {
                    continue;
                }

                // Collect actions
                let actions: Vec<&str> = match stmt.get("Action") {
                    Some(serde_json::Value::String(s)) => vec![s.as_str()],
                    Some(serde_json::Value::Array(arr)) => {
                        arr.iter().filter_map(|a| a.as_str()).collect()
                    }
                    _ => continue,
                };

                // Collect resource arns from the policy statement
                let resource_arns: Vec<&str> = match stmt.get("Resource") {
                    Some(serde_json::Value::String(s)) => {
                        if s == "*" {
                            // "Resource": "*" — emit nothing (too noisy)
                            continue;
                        }
                        vec![s.as_str()]
                    }
                    Some(serde_json::Value::Array(arr)) => {
                        let entries: Vec<&str> = arr.iter().filter_map(|a| a.as_str()).collect();
                        // If any entry is "*", skip the whole statement
                        if entries.contains(&"*") {
                            continue;
                        }
                        entries
                    }
                    _ => continue,
                };

                for action in &actions {
                    let reads = is_read_action(action);
                    let writes = is_write_action(action);

                    if !reads && !writes {
                        continue;
                    }

                    for policy_resource in &resource_arns {
                        // Match against each discovered native_id
                        for &native_id in &all_native_ids {
                            if arn_matches(policy_resource, native_id) {
                                if reads {
                                    edges.push(Edge {
                                        from_native_id: role_arn.clone(),
                                        to_native_id: native_id.to_owned(),
                                        edge_type: EdgeType::ReadsFrom,
                                    });
                                }
                                if writes {
                                    edges.push(Edge {
                                        from_native_id: role_arn.clone(),
                                        to_native_id: native_id.to_owned(),
                                        edge_type: EdgeType::WritesTo,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    edges
}

// ---------------------------------------------------------------------------
// Rule 2: assumes_edges
// ---------------------------------------------------------------------------

fn assumes_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    // Build a set of discoverable role/account native_ids.
    let discoverable_ids: HashSet<&str> = resources
        .iter()
        .filter(|r| matches!(r.canonical_type, CanonicalType::Iam))
        .map(|r| r.native_id.as_str())
        .collect();

    let mut edges = Vec::new();

    let iam_roles: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Iam)
        .collect();

    // Build Lambda function list for Service principal handling
    let lambda_functions: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::ServerlessFunction)
        .collect();

    for role in &iam_roles {
        let role_arn = &role.native_id;

        let trust_str = match role.properties.get("trust_policy").and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };

        let trust_doc: serde_json::Value = match serde_json::from_str(trust_str) {
            Ok(v) => v,
            Err(e) => {
                warn!(
                    role_arn = %role_arn,
                    error = %e,
                    "malformed trust_policy JSON; skipping"
                );
                continue;
            }
        };

        let stmts = statements(&trust_doc);
        if stmts.is_empty() {
            continue;
        }

        for stmt in stmts {
            // Only Allow (or missing Effect == assume Allow in trust policies)
            let effect = stmt
                .get("Effect")
                .and_then(|e| e.as_str())
                .unwrap_or("Allow");
            if !effect.eq_ignore_ascii_case("Allow") {
                continue;
            }

            let principal = match stmt.get("Principal") {
                Some(p) => p,
                None => continue,
            };

            // AWS principal: string or { "AWS": string|array }
            let aws_principals: Vec<&str> = match principal {
                serde_json::Value::String(s) => vec![s.as_str()],
                serde_json::Value::Object(map) => match map.get("AWS") {
                    Some(serde_json::Value::String(s)) => vec![s.as_str()],
                    Some(serde_json::Value::Array(arr)) => {
                        arr.iter().filter_map(|a| a.as_str()).collect()
                    }
                    _ => vec![],
                },
                _ => vec![],
            };

            for principal_arn in aws_principals {
                if discoverable_ids.contains(principal_arn) {
                    edges.push(Edge {
                        from_native_id: principal_arn.to_owned(),
                        to_native_id: role_arn.clone(),
                        edge_type: EdgeType::Assumes,
                    });
                } else if let Some(account_id) = parse_root_account_id(principal_arn) {
                    // `arn:aws:iam::{acct}:root` is the most common cross-account
                    // trust form.  Emit an edge keyed by the bare account id so that
                    // a discovered CloudAccount org node (whose native_id is the 12-
                    // digit account number) will be linked.  If no such node exists
                    // the store will drop the edge — that is acceptable.
                    edges.push(Edge {
                        from_native_id: account_id.to_owned(),
                        to_native_id: role_arn.clone(),
                        edge_type: EdgeType::Assumes,
                    });
                }
            }

            // Service principal: { "Service": string|array }
            let service_principals: Vec<&str> = if let serde_json::Value::Object(map) = principal {
                match map.get("Service") {
                    Some(serde_json::Value::String(s)) => vec![s.as_str()],
                    Some(serde_json::Value::Array(arr)) => {
                        arr.iter().filter_map(|a| a.as_str()).collect()
                    }
                    _ => vec![],
                }
            } else {
                vec![]
            };

            for svc in service_principals {
                if svc.eq_ignore_ascii_case("lambda.amazonaws.com") {
                    // Emit function ASSUMES role for each Lambda in the same account
                    // whose properties.role == this role's ARN.
                    for func in &lambda_functions {
                        if func.account_id == role.account_id {
                            let func_role = func
                                .properties
                                .get("role")
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            if func_role == role_arn {
                                edges.push(Edge {
                                    from_native_id: func.native_id.clone(),
                                    to_native_id: role_arn.clone(),
                                    edge_type: EdgeType::Assumes,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    edges
}

// ---------------------------------------------------------------------------
// Rule 3: encrypts_with_edges
// ---------------------------------------------------------------------------

fn encrypts_with_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    // Build index of KMS key native_ids for matching.
    let kms_keys: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::KeyManagement)
        .collect();

    let mut edges = Vec::new();

    for resource in resources {
        let kms_key_id = match resource
            .properties
            .get("kms_key_id")
            .and_then(|v| v.as_str())
        {
            Some(s) if !s.is_empty() => s,
            _ => continue,
        };

        // Match against KMS key native_ids: exact or suffix match on key id
        for key in &kms_keys {
            let key_arn = &key.native_id;
            let matched = kms_key_id == key_arn.as_str()
                // key id suffix match: arn ends with /KEY_ID
                || key_arn.ends_with(&format!("/{kms_key_id}"))
                // key id is the suffix of the ref
                || kms_key_id.ends_with(&format!("/{}", extract_key_id(key_arn)));

            if matched {
                edges.push(Edge {
                    from_native_id: resource.native_id.clone(),
                    to_native_id: key_arn.clone(),
                    edge_type: EdgeType::EncryptsWith,
                });
            }
        }
    }

    edges
}

/// Extract the key id from an ARN like `arn:aws:kms:...:key/KEY_ID`.
fn extract_key_id(arn: &str) -> &str {
    arn.rsplit('/').next().unwrap_or(arn)
}

/// If `principal` is a root-account ARN of the form
/// `arn:aws:iam::{account_id}:root`, return the bare 12-digit account id.
/// Returns `None` for any other ARN form.
fn parse_root_account_id(principal: &str) -> Option<&str> {
    // Expected structure: arn : aws : iam :: {account} : root
    // Split on ':' — indices: 0=arn 1=aws 2=iam 3=(region, empty) 4=account 5=root
    let parts: Vec<&str> = principal.splitn(6, ':').collect();
    if parts.len() == 6
        && parts[0] == "arn"
        && parts[2] == "iam"
        && parts[5] == "root"
        && !parts[4].is_empty()
    {
        Some(parts[4])
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// Rule 4: cdn_origin_edges
// ---------------------------------------------------------------------------

fn cdn_origin_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    // Build indexes for matching
    // LB: dns_name → native_id
    let lb_by_dns: HashMap<&str, &str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::LoadBalancer)
        .filter_map(|r| {
            let dns = r.properties.get("dns_name")?.as_str()?;
            if dns.is_empty() {
                None
            } else {
                Some((dns, r.native_id.as_str()))
            }
        })
        .collect();

    // ObjectStorage: name → native_id
    let buckets: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::ObjectStorage)
        .collect();

    let cdn_resources: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Cdn)
        .collect();

    let mut edges = Vec::new();

    for cdn in cdn_resources {
        let origins = match cdn.properties.get("origins").and_then(|v| v.as_array()) {
            Some(arr) => arr,
            None => continue,
        };

        for origin_val in origins {
            let origin = match origin_val.as_str() {
                Some(s) => s,
                None => continue,
            };

            // Match against LB dns_name (exact)
            if let Some(&lb_native_id) = lb_by_dns.get(origin) {
                edges.push(Edge {
                    from_native_id: cdn.native_id.clone(),
                    to_native_id: lb_native_id.to_owned(),
                    edge_type: EdgeType::RoutesTo,
                });
                continue;
            }

            // Match against ObjectStorage: origin starts with "{bucket_name}.s3"
            for bucket in &buckets {
                let bucket_name = &bucket.name;
                let s3_prefix = format!("{bucket_name}.s3");
                if origin.starts_with(&s3_prefix) {
                    edges.push(Edge {
                        from_native_id: cdn.native_id.clone(),
                        to_native_id: bucket.native_id.clone(),
                        edge_type: EdgeType::RoutesTo,
                    });
                    break;
                }
            }
        }
    }

    edges
}

// ---------------------------------------------------------------------------
// Rule 5: dns_target_edges
// ---------------------------------------------------------------------------

fn dns_target_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    // Build indexes for matching
    // LB: dns_name → native_id
    let lb_by_dns: HashMap<&str, &str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::LoadBalancer)
        .filter_map(|r| {
            let dns = r.properties.get("dns_name")?.as_str()?;
            if dns.is_empty() {
                None
            } else {
                Some((dns, r.native_id.as_str()))
            }
        })
        .collect();

    // CDN: domain_name → native_id
    let cdn_by_domain: HashMap<&str, &str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Cdn)
        .filter_map(|r| {
            let domain = r.properties.get("domain_name")?.as_str()?;
            if domain.is_empty() {
                None
            } else {
                Some((domain, r.native_id.as_str()))
            }
        })
        .collect();

    let dns_records: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| {
            r.canonical_type == CanonicalType::Dns
                && r.properties
                    .get("subtype")
                    .and_then(|v| v.as_str())
                    .map(|s| s == "record")
                    .unwrap_or(false)
        })
        .collect();

    let mut edges = Vec::new();

    for record in dns_records {
        let targets = match record.properties.get("targets").and_then(|v| v.as_array()) {
            Some(arr) => arr,
            None => continue,
        };

        for target_val in targets {
            let raw_target = match target_val.as_str() {
                Some(s) => s,
                None => continue,
            };

            // Route 53 console-created ALB aliases are prefixed with "dualstack."
            // Strip that prefix before looking up the LB dns_name so that both
            // "dualstack.my-alb.us-east-1.elb.amazonaws.com" and the bare form
            // "my-alb.us-east-1.elb.amazonaws.com" resolve to the same LB.
            let target = raw_target.strip_prefix("dualstack.").unwrap_or(raw_target);

            if let Some(&lb_native_id) = lb_by_dns.get(target) {
                edges.push(Edge {
                    from_native_id: record.native_id.clone(),
                    to_native_id: lb_native_id.to_owned(),
                    edge_type: EdgeType::RoutesTo,
                });
            } else if let Some(&cdn_native_id) = cdn_by_domain.get(target) {
                edges.push(Edge {
                    from_native_id: record.native_id.clone(),
                    to_native_id: cdn_native_id.to_owned(),
                    edge_type: EdgeType::RoutesTo,
                });
            }
        }
    }

    edges
}

// ---------------------------------------------------------------------------
// Rule 6: env_var_reference_edges
// ---------------------------------------------------------------------------

fn env_var_reference_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    // Build lookup indexes for matching env var values
    // native_ids (exact)
    let all_native_ids: HashSet<&str> = resources.iter().map(|r| r.native_id.as_str()).collect();

    // MessageQueue: name → native_id (for queue URL matching)
    let queue_by_name: HashMap<&str, &str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::MessageQueue)
        .map(|r| (r.name.as_str(), r.native_id.as_str()))
        .collect();

    // ObjectStorage: name → native_id
    let bucket_by_name: HashMap<&str, &str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::ObjectStorage)
        .map(|r| (r.name.as_str(), r.native_id.as_str()))
        .collect();

    let lambda_functions: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::ServerlessFunction)
        .collect();

    let mut edges = Vec::new();

    for func in lambda_functions {
        let env = match func.properties.get("env").and_then(|v| v.as_object()) {
            Some(obj) => obj,
            None => continue,
        };

        for (_key, val) in env {
            let value = match val.as_str() {
                Some(s) if !s.is_empty() && s != "<redacted>" => s,
                _ => continue,
            };

            // Exact match against any discovered native_id
            if all_native_ids.contains(value) {
                edges.push(Edge {
                    from_native_id: func.native_id.clone(),
                    // WRITES_TO: direction unknown statically; convention documented
                    // in module doc comment.
                    to_native_id: value.to_owned(),
                    edge_type: EdgeType::WritesTo,
                });
                continue;
            }

            // Match against queue names using URL-tail semantics to avoid false
            // positives where a queue name is a substring of an unrelated string
            // (e.g. queue "prod" must NOT match env value "production").
            // Two forms are accepted:
            //   1. Exact match:     value == queue_name
            //   2. SQS URL suffix:  value ends with "/{queue_name}"
            for (&queue_name, &queue_native_id) in &queue_by_name {
                let matched = value == queue_name || value.ends_with(&format!("/{queue_name}"));
                if matched {
                    edges.push(Edge {
                        from_native_id: func.native_id.clone(),
                        to_native_id: queue_native_id.to_owned(),
                        edge_type: EdgeType::WritesTo,
                    });
                    break;
                }
            }

            // Match against bucket names
            for (&bucket_name, &bucket_native_id) in &bucket_by_name {
                if value == bucket_name {
                    edges.push(Edge {
                        from_native_id: func.native_id.clone(),
                        to_native_id: bucket_native_id.to_owned(),
                        edge_type: EdgeType::WritesTo,
                    });
                    break;
                }
            }
        }
    }

    edges
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, ResourceState};

    // Helper to build a minimal CanonicalResource for testing.
    fn make_resource(
        canonical_type: CanonicalType,
        native_id: &str,
        name: &str,
        account_id: &str,
        properties: serde_json::Value,
    ) -> CanonicalResource {
        CanonicalResource {
            canonical_type,
            provider: "aws".into(),
            native_id: native_id.into(),
            account_id: account_id.into(),
            region: "us-east-1".into(),
            name: name.into(),
            properties,
            snapshot_id: "snap-test".into(),
            state: ResourceState::Active,
            discovered_at: "2026-06-12T00:00:00Z".into(),
        }
    }

    // -----------------------------------------------------------------------
    // Rule 1: iam_action_edges
    // -----------------------------------------------------------------------

    #[test]
    fn iam_action_reads_from_bucket_exact_match() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::my-bucket",
            "my-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": ["s3:GetObject", "s3:ListBucket"],
                "Resource": ["arn:aws:s3:::my-bucket", "arn:aws:s3:::my-bucket/*"]
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/ReadRole",
            "ReadRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role.clone(), bucket.clone()];
        let edges = iam_action_edges(&resources);

        let reads_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::ReadsFrom)
            .collect();
        assert!(
            !reads_edges.is_empty(),
            "expected at least one READS_FROM edge"
        );
        // All reads-from edges should be from the role
        for e in &reads_edges {
            assert_eq!(e.from_native_id, role.native_id);
            assert_eq!(e.to_native_id, bucket.native_id);
        }
        // No writes edges for s3:Get/List
        let write_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert!(write_edges.is_empty(), "no WRITES_TO for read-only actions");
    }

    #[test]
    fn iam_action_writes_to_queue() {
        let queue = make_resource(
            CanonicalType::MessageQueue,
            "arn:aws:sqs:us-east-1:111111111111:my-queue",
            "my-queue",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "sqs:SendMessage",
                "Resource": "arn:aws:sqs:us-east-1:111111111111:my-queue"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/WriteRole",
            "WriteRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role.clone(), queue.clone()];
        let edges = iam_action_edges(&resources);

        let write_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert_eq!(write_edges.len(), 1, "expected one WRITES_TO edge");
        assert_eq!(write_edges[0].from_native_id, role.native_id);
        assert_eq!(write_edges[0].to_native_id, queue.native_id);

        // No reads edges for sqs:SendMessage
        let reads_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::ReadsFrom)
            .collect();
        assert!(reads_edges.is_empty(), "no READS_FROM for SendMessage");
    }

    #[test]
    fn iam_action_wildcard_resource_star_emits_no_edges() {
        // MANDATORY: "Resource": "*" must never produce edges.
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::my-bucket",
            "my-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": "*"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/StarRole",
            "StarRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role, bucket];
        let edges = iam_action_edges(&resources);
        assert!(
            edges.is_empty(),
            "Resource:* must produce no edges; got: {edges:?}"
        );
    }

    #[test]
    fn iam_action_service_wildcard_counts_as_both_read_and_write() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::wild-bucket",
            "wild-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:*",
                "Resource": "arn:aws:s3:::wild-bucket"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/WildRole",
            "WildRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role.clone(), bucket.clone()];
        let edges = iam_action_edges(&resources);

        let reads: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::ReadsFrom)
            .collect();
        let writes: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();

        assert!(!reads.is_empty(), "s3:* should produce READS_FROM");
        assert!(!writes.is_empty(), "s3:* should produce WRITES_TO");
    }

    #[test]
    fn iam_action_deny_effect_produces_no_edges() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::deny-bucket",
            "deny-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Action": "s3:GetObject",
                "Resource": "arn:aws:s3:::deny-bucket"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/DenyRole",
            "DenyRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role, bucket];
        let edges = iam_action_edges(&resources);
        assert!(edges.is_empty(), "Deny statements must not produce edges");
    }

    #[test]
    fn iam_action_malformed_json_skipped_with_no_panic() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::safe-bucket",
            "safe-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        // Two docs: one malformed, one valid
        let good_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": "arn:aws:s3:::safe-bucket"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/MixedRole",
            "MixedRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": ["{not valid json", good_doc],
            }),
        );

        let resources = vec![role, bucket];
        // Should not panic, and should still produce edges from the valid doc
        let edges = iam_action_edges(&resources);
        let reads: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::ReadsFrom)
            .collect();
        assert_eq!(reads.len(), 1, "valid doc should still produce an edge");
    }

    #[test]
    fn iam_action_trailing_slash_star_matches_bucket_arn() {
        // "arn:aws:s3:::bucket/*" should match the bucket native_id "arn:aws:s3:::bucket"
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::my-bucket",
            "my-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:PutObject",
                "Resource": "arn:aws:s3:::my-bucket/*"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/PutRole",
            "PutRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role.clone(), bucket.clone()];
        let edges = iam_action_edges(&resources);

        let writes: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].from_native_id, role.native_id);
        assert_eq!(writes[0].to_native_id, bucket.native_id);
    }

    // -----------------------------------------------------------------------
    // Rule 2: assumes_edges
    // -----------------------------------------------------------------------

    #[test]
    fn assumes_edge_from_aws_principal() {
        let target_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/TargetRole",
            "TargetRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {
                            "AWS": "arn:aws:iam::111111111111:role/CallerRole"
                        },
                        "Action": "sts:AssumeRole"
                    }]
                }).to_string(),
                "policy_documents": [],
            }),
        );

        let caller_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/CallerRole",
            "CallerRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "{}",
                "policy_documents": [],
            }),
        );

        let resources = vec![target_role.clone(), caller_role.clone()];
        let edges = assumes_edges(&resources);

        let assume_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Assumes)
            .collect();
        assert_eq!(assume_edges.len(), 1);
        assert_eq!(assume_edges[0].from_native_id, caller_role.native_id);
        assert_eq!(assume_edges[0].to_native_id, target_role.native_id);
    }

    #[test]
    fn assumes_edge_lambda_service_principal_with_role_match() {
        let exec_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/LambdaExecRole",
            "LambdaExecRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {
                            "Service": "lambda.amazonaws.com"
                        },
                        "Action": "sts:AssumeRole"
                    }]
                }).to_string(),
                "policy_documents": [],
            }),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:my-fn",
            "my-fn",
            "111111111111",
            serde_json::json!({
                "role": "arn:aws:iam::111111111111:role/LambdaExecRole",
                "env": {},
            }),
        );

        // A second function in same account but different role — should NOT get edge
        let func2 = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:other-fn",
            "other-fn",
            "111111111111",
            serde_json::json!({
                "role": "arn:aws:iam::111111111111:role/OtherRole",
                "env": {},
            }),
        );

        let resources = vec![exec_role.clone(), func.clone(), func2.clone()];
        let edges = assumes_edges(&resources);

        let assume_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Assumes)
            .collect();
        assert_eq!(
            assume_edges.len(),
            1,
            "only the matching function should get an edge"
        );
        assert_eq!(assume_edges[0].from_native_id, func.native_id);
        assert_eq!(assume_edges[0].to_native_id, exec_role.native_id);
    }

    #[test]
    fn assumes_no_edge_when_principal_not_discovered() {
        // The trust policy references an ARN not in the discovered resource set
        let target_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/TargetRole",
            "TargetRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {
                            "AWS": "arn:aws:iam::999999999999:role/ExternalRole"
                        },
                        "Action": "sts:AssumeRole"
                    }]
                }).to_string(),
                "policy_documents": [],
            }),
        );

        let resources = vec![target_role];
        let edges = assumes_edges(&resources);
        assert!(
            edges.is_empty(),
            "no edge when principal not in discovered graph"
        );
    }

    // -----------------------------------------------------------------------
    // Rule 3: encrypts_with_edges
    // -----------------------------------------------------------------------

    #[test]
    fn encrypts_with_exact_arn_match() {
        let key = make_resource(
            CanonicalType::KeyManagement,
            "arn:aws:kms:us-east-1:111111111111:key/mrk-abc123",
            "mrk-abc123",
            "111111111111",
            serde_json::json!({"enabled": true}),
        );

        let secret = make_resource(
            CanonicalType::SecretsManager,
            "arn:aws:secretsmanager:us-east-1:111111111111:secret:my-secret-ABCDEF",
            "my-secret",
            "111111111111",
            serde_json::json!({
                "kms_key_id": "arn:aws:kms:us-east-1:111111111111:key/mrk-abc123",
            }),
        );

        let resources = vec![key.clone(), secret.clone()];
        let edges = encrypts_with_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, secret.native_id);
        assert_eq!(edges[0].to_native_id, key.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::EncryptsWith);
    }

    #[test]
    fn encrypts_with_bare_key_id_suffix_match() {
        let key = make_resource(
            CanonicalType::KeyManagement,
            "arn:aws:kms:us-east-1:111111111111:key/mrk-abc123",
            "mrk-abc123",
            "111111111111",
            serde_json::json!({"enabled": true}),
        );

        let secret = make_resource(
            CanonicalType::SecretsManager,
            "arn:aws:secretsmanager:us-east-1:111111111111:secret:other-ABCDEF",
            "other",
            "111111111111",
            serde_json::json!({
                "kms_key_id": "mrk-abc123",  // bare key id, not full ARN
            }),
        );

        let resources = vec![key.clone(), secret.clone()];
        let edges = encrypts_with_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, secret.native_id);
        assert_eq!(edges[0].to_native_id, key.native_id);
    }

    #[test]
    fn encrypts_with_no_edge_when_key_not_discovered() {
        let secret = make_resource(
            CanonicalType::SecretsManager,
            "arn:aws:secretsmanager:us-east-1:111111111111:secret:lonely-ABCDEF",
            "lonely",
            "111111111111",
            serde_json::json!({
                "kms_key_id": "arn:aws:kms:us-east-1:111111111111:key/unknown-key",
            }),
        );

        let resources = vec![secret];
        let edges = encrypts_with_edges(&resources);
        assert!(
            edges.is_empty(),
            "no edge when key not in discovered resources"
        );
    }

    // -----------------------------------------------------------------------
    // Rule 4: cdn_origin_edges
    // -----------------------------------------------------------------------

    #[test]
    fn cdn_origin_matches_load_balancer_dns_name() {
        let lb = make_resource(
            CanonicalType::LoadBalancer,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc",
            "my-alb",
            "111111111111",
            serde_json::json!({
                "dns_name": "my-alb-123.us-east-1.elb.amazonaws.com",
            }),
        );

        let cdn = make_resource(
            CanonicalType::Cdn,
            "arn:aws:cloudfront::111111111111:distribution/ABCDEF",
            "d111.cloudfront.net",
            "111111111111",
            serde_json::json!({
                "domain_name": "d111.cloudfront.net",
                "origins": ["my-alb-123.us-east-1.elb.amazonaws.com"],
            }),
        );

        let resources = vec![lb.clone(), cdn.clone()];
        let edges = cdn_origin_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, cdn.native_id);
        assert_eq!(edges[0].to_native_id, lb.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
    }

    #[test]
    fn cdn_origin_matches_s3_bucket() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::my-static-bucket",
            "my-static-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let cdn = make_resource(
            CanonicalType::Cdn,
            "arn:aws:cloudfront::111111111111:distribution/XYZDEF",
            "d222.cloudfront.net",
            "111111111111",
            serde_json::json!({
                "domain_name": "d222.cloudfront.net",
                "origins": ["my-static-bucket.s3.amazonaws.com"],
            }),
        );

        let resources = vec![bucket.clone(), cdn.clone()];
        let edges = cdn_origin_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, cdn.native_id);
        assert_eq!(edges[0].to_native_id, bucket.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
    }

    #[test]
    fn cdn_origin_no_edge_when_no_match() {
        let cdn = make_resource(
            CanonicalType::Cdn,
            "arn:aws:cloudfront::111111111111:distribution/NOEDGE",
            "d333.cloudfront.net",
            "111111111111",
            serde_json::json!({
                "domain_name": "d333.cloudfront.net",
                "origins": ["unknown-origin.example.com"],
            }),
        );

        let resources = vec![cdn];
        let edges = cdn_origin_edges(&resources);
        assert!(
            edges.is_empty(),
            "no edge when origin not in discovered resources"
        );
    }

    // -----------------------------------------------------------------------
    // Rule 5: dns_target_edges
    // -----------------------------------------------------------------------

    #[test]
    fn dns_target_matches_load_balancer() {
        let lb = make_resource(
            CanonicalType::LoadBalancer,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/api-alb/abc",
            "api-alb",
            "111111111111",
            serde_json::json!({
                "dns_name": "api-alb-456.us-east-1.elb.amazonaws.com",
            }),
        );

        let record = make_resource(
            CanonicalType::Dns,
            "/hostedzone/Z1D633PJN98FT9/api.example.com/A",
            "api.example.com A",
            "111111111111",
            serde_json::json!({
                "subtype": "record",
                "type": "A",
                "ttl": 300,
                "targets": ["api-alb-456.us-east-1.elb.amazonaws.com"],
            }),
        );

        let resources = vec![lb.clone(), record.clone()];
        let edges = dns_target_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, record.native_id);
        assert_eq!(edges[0].to_native_id, lb.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
    }

    #[test]
    fn dns_target_matches_cdn_domain() {
        let cdn = make_resource(
            CanonicalType::Cdn,
            "arn:aws:cloudfront::111111111111:distribution/DNSTEST",
            "d444.cloudfront.net",
            "111111111111",
            serde_json::json!({
                "domain_name": "d444.cloudfront.net",
                "origins": [],
            }),
        );

        let record = make_resource(
            CanonicalType::Dns,
            "/hostedzone/Z1D633PJN98FT9/www.example.com/A",
            "www.example.com A",
            "111111111111",
            serde_json::json!({
                "subtype": "record",
                "type": "A",
                "ttl": 60,
                "targets": ["d444.cloudfront.net"],
            }),
        );

        let resources = vec![cdn.clone(), record.clone()];
        let edges = dns_target_edges(&resources);

        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].from_native_id, record.native_id);
        assert_eq!(edges[0].to_native_id, cdn.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
    }

    #[test]
    fn dns_target_no_edge_for_unresolvable_target() {
        let record = make_resource(
            CanonicalType::Dns,
            "/hostedzone/Z1D633PJN98FT9/nxd.example.com/A",
            "nxd.example.com A",
            "111111111111",
            serde_json::json!({
                "subtype": "record",
                "type": "A",
                "ttl": 300,
                "targets": ["192.0.2.1"],
            }),
        );

        // Only a zone; no matching LB or CDN
        let zone = make_resource(
            CanonicalType::Dns,
            "/hostedzone/Z1D633PJN98FT9",
            "example.com.",
            "111111111111",
            serde_json::json!({
                "zone_name": "example.com.",
                "private": false,
            }),
        );

        let resources = vec![zone, record];
        let edges = dns_target_edges(&resources);
        assert!(edges.is_empty(), "raw IP should not produce edges");
    }

    // -----------------------------------------------------------------------
    // Rule 6: env_var_reference_edges
    // -----------------------------------------------------------------------

    #[test]
    fn env_var_reference_exact_native_id_match() {
        let queue = make_resource(
            CanonicalType::MessageQueue,
            "arn:aws:sqs:us-east-1:111111111111:work-queue",
            "work-queue",
            "111111111111",
            serde_json::json!({}),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:worker",
            "worker",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "QUEUE_URL": "arn:aws:sqs:us-east-1:111111111111:work-queue",
                },
            }),
        );

        let resources = vec![func.clone(), queue.clone()];
        let edges = env_var_reference_edges(&resources);

        let writes: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].from_native_id, func.native_id);
        assert_eq!(writes[0].to_native_id, queue.native_id);
    }

    #[test]
    fn env_var_reference_bucket_name_match() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::output-bucket",
            "output-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:uploader",
            "uploader",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "OUTPUT_BUCKET": "output-bucket",
                },
            }),
        );

        let resources = vec![func.clone(), bucket.clone()];
        let edges = env_var_reference_edges(&resources);

        let writes: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].from_native_id, func.native_id);
        assert_eq!(writes[0].to_native_id, bucket.native_id);
    }

    #[test]
    fn env_var_reference_redacted_values_skipped() {
        let queue = make_resource(
            CanonicalType::MessageQueue,
            "arn:aws:sqs:us-east-1:111111111111:secret-queue",
            "secret-queue",
            "111111111111",
            serde_json::json!({}),
        );

        // The env var value is "<redacted>" — should not produce an edge
        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:sensitive-fn",
            "sensitive-fn",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "SECRET_QUEUE_URL": "<redacted>",
                },
            }),
        );

        let resources = vec![func, queue];
        let edges = env_var_reference_edges(&resources);
        assert!(edges.is_empty(), "redacted values should not produce edges");
    }

    #[test]
    fn env_var_no_edge_when_value_not_a_reference() {
        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:simple-fn",
            "simple-fn",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "LOG_LEVEL": "DEBUG",
                    "REGION": "us-east-1",
                },
            }),
        );

        let resources = vec![func];
        let edges = env_var_reference_edges(&resources);
        assert!(edges.is_empty(), "plain env vars should not produce edges");
    }

    // -----------------------------------------------------------------------
    // Integration: infer_edges composes multiple rules
    // -----------------------------------------------------------------------

    #[test]
    fn infer_edges_composes_all_rules() {
        // Build a mini-graph: role with policies, lambda with env, bucket, key, cdn
        let key = make_resource(
            CanonicalType::KeyManagement,
            "arn:aws:kms:us-east-1:111111111111:key/int-key",
            "int-key",
            "111111111111",
            serde_json::json!({"enabled": true}),
        );

        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::int-bucket",
            "int-bucket",
            "111111111111",
            serde_json::json!({
                "kms_key_id": "arn:aws:kms:us-east-1:111111111111:key/int-key",
            }),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "s3:GetObject",
                "Resource": "arn:aws:s3:::int-bucket"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/IntRole",
            "IntRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": serde_json::json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": { "Service": "lambda.amazonaws.com" },
                        "Action": "sts:AssumeRole"
                    }]
                }).to_string(),
                "policy_documents": [policy_doc],
            }),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:int-fn",
            "int-fn",
            "111111111111",
            serde_json::json!({
                "role": "arn:aws:iam::111111111111:role/IntRole",
                "env": {
                    "BUCKET_NAME": "int-bucket",
                },
            }),
        );

        let resources = vec![key.clone(), bucket.clone(), role.clone(), func.clone()];
        let edges = infer_edges(&resources);

        // Rule 1: role READS_FROM bucket
        let reads: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::ReadsFrom
                    && e.from_native_id == role.native_id
                    && e.to_native_id == bucket.native_id
            })
            .collect();
        assert!(!reads.is_empty(), "rule 1: role should READS_FROM bucket");

        // Rule 2: func ASSUMES role
        let assumes: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::Assumes
                    && e.from_native_id == func.native_id
                    && e.to_native_id == role.native_id
            })
            .collect();
        assert!(!assumes.is_empty(), "rule 2: func should ASSUMES role");

        // Rule 3: bucket ENCRYPTS_WITH key
        let encrypts: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::EncryptsWith
                    && e.from_native_id == bucket.native_id
                    && e.to_native_id == key.native_id
            })
            .collect();
        assert!(
            !encrypts.is_empty(),
            "rule 3: bucket should ENCRYPTS_WITH key"
        );

        // Rule 6: func WRITES_TO bucket (via env var)
        let writes_env: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::WritesTo
                    && e.from_native_id == func.native_id
                    && e.to_native_id == bucket.native_id
            })
            .collect();
        assert!(
            !writes_env.is_empty(),
            "rule 6: func should WRITES_TO bucket via env"
        );
    }

    // -----------------------------------------------------------------------
    // I1: queue env-var matching — URL-tail semantics
    // -----------------------------------------------------------------------

    #[test]
    fn i1_queue_env_var_substring_no_false_positive() {
        // queue "prod" must NOT match env value "production"
        let queue = make_resource(
            CanonicalType::MessageQueue,
            "arn:aws:sqs:us-east-1:111111111111:prod",
            "prod",
            "111111111111",
            serde_json::json!({}),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:fn1",
            "fn1",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "ENV_NAME": "production",
                },
            }),
        );

        let resources = vec![func, queue];
        let edges = env_var_reference_edges(&resources);
        assert!(
            edges.is_empty(),
            "queue 'prod' must not match env value 'production'; got: {edges:?}"
        );
    }

    #[test]
    fn i1_queue_env_var_sqs_url_suffix_matches() {
        // SQS URL ending with "/prod" must match queue "prod"
        let queue = make_resource(
            CanonicalType::MessageQueue,
            "arn:aws:sqs:us-east-1:111111111111:prod",
            "prod",
            "111111111111",
            serde_json::json!({}),
        );

        let func = make_resource(
            CanonicalType::ServerlessFunction,
            "arn:aws:lambda:us-east-1:111111111111:function:fn2",
            "fn2",
            "111111111111",
            serde_json::json!({
                "role": "",
                "env": {
                    "QUEUE_URL": "https://sqs.us-east-1.amazonaws.com/111111111111/prod",
                },
            }),
        );

        let resources = vec![func.clone(), queue.clone()];
        let edges = env_var_reference_edges(&resources);

        let writes: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::WritesTo)
            .collect();
        assert_eq!(
            writes.len(),
            1,
            "SQS URL ending in '/prod' should match queue 'prod'"
        );
        assert_eq!(writes[0].from_native_id, func.native_id);
        assert_eq!(writes[0].to_native_id, queue.native_id);
    }

    // -----------------------------------------------------------------------
    // I2: single-object Statement in trust policy
    // -----------------------------------------------------------------------

    #[test]
    fn i2_single_object_statement_trust_policy_produces_assumes_edge() {
        let caller_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/CallerRole",
            "CallerRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "{}",
                "policy_documents": [],
            }),
        );

        // Trust policy with Statement as a single object (not an array)
        let trust_str = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": {
                "Effect": "Allow",
                "Principal": {
                    "AWS": "arn:aws:iam::111111111111:role/CallerRole"
                },
                "Action": "sts:AssumeRole"
            }
        })
        .to_string();

        let target_role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/TargetRole",
            "TargetRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": trust_str,
                "policy_documents": [],
            }),
        );

        let resources = vec![caller_role.clone(), target_role.clone()];
        let edges = assumes_edges(&resources);

        let assume_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Assumes)
            .collect();
        assert_eq!(
            assume_edges.len(),
            1,
            "single-object Statement trust policy must produce ASSUMES edge"
        );
        assert_eq!(assume_edges[0].from_native_id, caller_role.native_id);
        assert_eq!(assume_edges[0].to_native_id, target_role.native_id);
    }

    // -----------------------------------------------------------------------
    // I3: dualstack. prefix stripping in DNS targets
    // -----------------------------------------------------------------------

    #[test]
    fn i3_dualstack_prefix_stripped_for_lb_lookup() {
        let lb = make_resource(
            CanonicalType::LoadBalancer,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc",
            "my-alb",
            "111111111111",
            serde_json::json!({
                "dns_name": "my-alb.us-east-1.elb.amazonaws.com",
            }),
        );

        let record = make_resource(
            CanonicalType::Dns,
            "/hostedzone/Z1D633PJN98FT9/svc.example.com/A",
            "svc.example.com A",
            "111111111111",
            serde_json::json!({
                "subtype": "record",
                "type": "A",
                "ttl": 300,
                "targets": ["dualstack.my-alb.us-east-1.elb.amazonaws.com"],
            }),
        );

        let resources = vec![lb.clone(), record.clone()];
        let edges = dns_target_edges(&resources);

        assert_eq!(edges.len(), 1, "dualstack. alias must resolve to LB");
        assert_eq!(edges[0].from_native_id, record.native_id);
        assert_eq!(edges[0].to_native_id, lb.native_id);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
    }

    // -----------------------------------------------------------------------
    // I4: root-account principals in trust policies
    // -----------------------------------------------------------------------

    #[test]
    fn i4_root_principal_emits_assumes_edge_from_account_id() {
        let trust_str = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {
                    "AWS": "arn:aws:iam::222222222222:root"
                },
                "Action": "sts:AssumeRole"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/CrossAccountRole",
            "CrossAccountRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": trust_str,
                "policy_documents": [],
            }),
        );

        let resources = vec![role.clone()];
        let edges = assumes_edges(&resources);

        let assume_edges: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Assumes)
            .collect();
        assert_eq!(
            assume_edges.len(),
            1,
            "root principal must produce an ASSUMES edge keyed by account id"
        );
        assert_eq!(assume_edges[0].from_native_id, "222222222222");
        assert_eq!(assume_edges[0].to_native_id, role.native_id);
    }

    // -----------------------------------------------------------------------
    // I5: S3 key-prefix resource ARNs match the bucket
    // -----------------------------------------------------------------------

    #[test]
    fn i5_s3_key_prefix_arn_matches_bucket() {
        assert!(
            arn_matches("arn:aws:s3:::my-bucket/uploads/*", "arn:aws:s3:::my-bucket"),
            "key-prefix ARN must match the bucket native_id"
        );
    }

    #[test]
    fn i5_s3_key_prefix_arn_does_not_match_different_bucket() {
        assert!(
            !arn_matches(
                "arn:aws:s3:::my-bucket/uploads/*",
                "arn:aws:s3:::my-bucket2"
            ),
            "key-prefix ARN must not match a differently-named bucket"
        );
    }

    // -----------------------------------------------------------------------
    // I6: Action:"*" emits both READS_FROM and WRITES_TO
    // -----------------------------------------------------------------------

    #[test]
    fn i6_action_star_emits_both_reads_and_writes() {
        let bucket = make_resource(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::target-bucket",
            "target-bucket",
            "111111111111",
            serde_json::json!({}),
        );

        let policy_doc = serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": "*",
                "Resource": "arn:aws:s3:::target-bucket"
            }]
        })
        .to_string();

        let role = make_resource(
            CanonicalType::Iam,
            "arn:aws:iam::111111111111:role/StarActionRole",
            "StarActionRole",
            "111111111111",
            serde_json::json!({
                "trust_policy": "",
                "policy_documents": [policy_doc],
            }),
        );

        let resources = vec![role.clone(), bucket.clone()];
        let edges = iam_action_edges(&resources);

        let reads: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::ReadsFrom
                    && e.from_native_id == role.native_id
                    && e.to_native_id == bucket.native_id
            })
            .collect();
        let writes: Vec<_> = edges
            .iter()
            .filter(|e| {
                e.edge_type == EdgeType::WritesTo
                    && e.from_native_id == role.native_id
                    && e.to_native_id == bucket.native_id
            })
            .collect();

        assert!(
            !reads.is_empty(),
            "Action:'*' with concrete resource must produce READS_FROM"
        );
        assert!(
            !writes.is_empty(),
            "Action:'*' with concrete resource must produce WRITES_TO"
        );
    }
}
