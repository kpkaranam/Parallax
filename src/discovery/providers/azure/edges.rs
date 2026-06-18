use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};

/// Azure-native edge inference over the run's resources. Rules:
/// - user-assigned managed identity (`identity.userAssignedIdentities` keys) → ASSUMES the Iam resource,
/// - Key Vault reference (`https://<vault>.vault.azure.net`) in properties → ENCRYPTS_WITH the vault,
/// - a VirtualNetwork native_id referenced in properties (subnet/vnet) → ROUTES_TO the vnet,
/// - a data-store native_id referenced in properties → READS_FROM the store.
///
/// Edges are emitted only between two discovered canonical resources.
pub fn infer_azure_edges(resources: &[CanonicalResource]) -> Vec<Edge> {
    let iam: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::Iam)
        .collect();
    let vaults: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::KeyManagement)
        .collect();
    let vnets: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::VirtualNetwork)
        .collect();
    let stores: Vec<&CanonicalResource> = resources
        .iter()
        .filter(|r| {
            matches!(
                r.canonical_type,
                CanonicalType::ObjectStorage
                    | CanonicalType::RelationalDb
                    | CanonicalType::NoSqlDb
                    | CanonicalType::Cache
                    | CanonicalType::MessageQueue
            )
        })
        .collect();

    let mut edges = Vec::new();
    for r in resources {
        let props_lower = r.properties.to_string().to_ascii_lowercase();

        // 1. user-assigned managed identity → ASSUMES
        if let Some(ua) = r
            .properties
            .pointer("/identity/userAssignedIdentities")
            .and_then(|v| v.as_object())
        {
            for id_key in ua.keys() {
                if let Some(t) = iam
                    .iter()
                    .find(|i| i.native_id.eq_ignore_ascii_case(id_key))
                {
                    edges.push(Edge {
                        from_native_id: r.native_id.clone(),
                        to_native_id: t.native_id.clone(),
                        edge_type: EdgeType::Assumes,
                    });
                }
            }
        }

        // 2. Key Vault reference → ENCRYPTS_WITH
        for v in &vaults {
            if r.native_id == v.native_id {
                continue;
            }
            let needle = format!("https://{}.vault.azure.net", v.name.to_ascii_lowercase());
            if props_lower.contains(&needle) {
                edges.push(Edge {
                    from_native_id: r.native_id.clone(),
                    to_native_id: v.native_id.clone(),
                    edge_type: EdgeType::EncryptsWith,
                });
            }
        }

        // 3. subnet/vnet reference → ROUTES_TO
        for vn in &vnets {
            if r.native_id == vn.native_id {
                continue;
            }
            if props_lower.contains(&vn.native_id.to_ascii_lowercase()) {
                edges.push(Edge {
                    from_native_id: r.native_id.clone(),
                    to_native_id: vn.native_id.clone(),
                    edge_type: EdgeType::RoutesTo,
                });
            }
        }

        // 4. data-store id reference → READS_FROM
        for s in &stores {
            if r.native_id == s.native_id {
                continue;
            }
            if props_lower.contains(&s.native_id.to_ascii_lowercase()) {
                edges.push(Edge {
                    from_native_id: r.native_id.clone(),
                    to_native_id: s.native_id.clone(),
                    edge_type: EdgeType::ReadsFrom,
                });
            }
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ResourceState;

    fn r(ct: CanonicalType, nid: &str, name: &str, props: serde_json::Value) -> CanonicalResource {
        CanonicalResource {
            canonical_type: ct,
            provider: "azure".into(),
            native_id: nid.into(),
            account_id: "sub-1".into(),
            region: "eastus".into(),
            name: name.into(),
            properties: props,
            snapshot_id: String::new(),
            state: ResourceState::Active,
            discovered_at: String::new(),
        }
    }

    #[test]
    fn vm_assumes_user_assigned_identity() {
        let resources = vec![
            r(
                CanonicalType::Iam,
                "/subscriptions/sub-1/.../userAssignedIdentities/uai1",
                "uai1",
                serde_json::json!({}),
            ),
            r(
                CanonicalType::VirtualMachine,
                "/subscriptions/sub-1/.../virtualMachines/vm1",
                "vm1",
                serde_json::json!({ "identity": { "userAssignedIdentities": {
                    "/subscriptions/sub-1/.../userAssignedIdentities/uai1": {}
                } } }),
            ),
        ];
        let edges = infer_azure_edges(&resources);
        assert!(edges.iter().any(|e| e.edge_type == EdgeType::Assumes
            && e.from_native_id.ends_with("vm1")
            && e.to_native_id.ends_with("uai1")));
    }

    #[test]
    fn storage_encrypts_with_referenced_vault() {
        let resources = vec![
            r(
                CanonicalType::KeyManagement,
                "/subscriptions/sub-1/.../vaults/kv1",
                "kv1",
                serde_json::json!({}),
            ),
            r(
                CanonicalType::ObjectStorage,
                "/subscriptions/sub-1/.../storageAccounts/sa1",
                "sa1",
                serde_json::json!({ "properties": { "encryption": {
                    "keyVaultProperties": { "keyVaultUri": "https://kv1.vault.azure.net/keys/k" }
                } } }),
            ),
        ];
        let edges = infer_azure_edges(&resources);
        assert!(edges.iter().any(|e| e.edge_type == EdgeType::EncryptsWith
            && e.from_native_id.ends_with("sa1")
            && e.to_native_id.ends_with("kv1")));
    }

    #[test]
    fn vm_routes_to_referenced_vnet_and_reads_from_store() {
        let resources = vec![
            r(
                CanonicalType::VirtualNetwork,
                "/subscriptions/sub-1/.../virtualNetworks/vnet1",
                "vnet1",
                serde_json::json!({}),
            ),
            r(
                CanonicalType::ObjectStorage,
                "/subscriptions/sub-1/.../storageAccounts/sa1",
                "sa1",
                serde_json::json!({}),
            ),
            r(
                CanonicalType::VirtualMachine,
                "/subscriptions/sub-1/.../virtualMachines/vm1",
                "vm1",
                serde_json::json!({ "properties": {
                    "subnet": "/subscriptions/sub-1/.../virtualNetworks/vnet1/subnets/s1",
                    "store": "/subscriptions/sub-1/.../storageAccounts/sa1"
                } }),
            ),
        ];
        let edges = infer_azure_edges(&resources);
        assert!(edges
            .iter()
            .any(|e| e.edge_type == EdgeType::RoutesTo && e.to_native_id.ends_with("vnet1")));
        assert!(edges
            .iter()
            .any(|e| e.edge_type == EdgeType::ReadsFrom && e.to_native_id.ends_with("sa1")));
    }
}
