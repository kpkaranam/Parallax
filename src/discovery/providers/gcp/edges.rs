use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};

/// GCP-shaped edge inference over the run's resources. v1 rules:
/// - a resource with `serviceAccountEmail` ASSUMES the matching ServiceAccount,
/// - a resource with `kmsKeyName` ENCRYPTS_WITH the matching CryptoKey.
///
/// Matching is by substring of the service-account email / key name within the
/// IAM/KMS resource's native_id (GCP ids embed the email / key path).
pub fn infer_gcp_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    let sa: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Iam)
        .collect();
    let kms: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::KeyManagement)
        .collect();
    let mut edges = Vec::new();
    for r in resources {
        if let Some(email) = r
            .properties
            .get("serviceAccountEmail")
            .and_then(|v| v.as_str())
        {
            if let Some(target) = sa.iter().find(|s| s.native_id.contains(email)) {
                edges.push(Edge {
                    from_native_id: r.native_id.clone(),
                    to_native_id: target.native_id.clone(),
                    edge_type: EdgeType::Assumes,
                });
            }
        }
        if let Some(key) = r.properties.get("kmsKeyName").and_then(|v| v.as_str()) {
            if let Some(target) = kms.iter().find(|k| k.native_id.contains(key)) {
                edges.push(Edge {
                    from_native_id: r.native_id.clone(),
                    to_native_id: target.native_id.clone(),
                    edge_type: EdgeType::EncryptsWith,
                });
            }
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalResource, CanonicalType, EdgeType, ResourceState};

    fn r(ct: CanonicalType, nid: &str, props: serde_json::Value) -> CanonicalResource {
        CanonicalResource {
            canonical_type: ct,
            provider: "gcp".into(),
            native_id: nid.into(),
            account_id: "p".into(),
            region: "us".into(),
            name: nid.into(),
            properties: props,
            snapshot_id: String::new(),
            state: ResourceState::Active,
            discovered_at: String::new(),
        }
    }

    #[test]
    fn function_assumes_its_service_account() {
        let resources = vec![
            r(
                CanonicalType::Iam,
                "//iam/sa/app@x.iam",
                serde_json::json!({}),
            ),
            r(
                CanonicalType::ServerlessFunction,
                "//fn/f1",
                serde_json::json!({ "serviceAccountEmail": "app@x.iam" }),
            ),
        ];
        let edges = infer_gcp_edges(&resources);
        assert!(edges.iter().any(|e| e.from_native_id == "//fn/f1"
            && e.to_native_id == "//iam/sa/app@x.iam"
            && e.edge_type == EdgeType::Assumes));
    }
}
