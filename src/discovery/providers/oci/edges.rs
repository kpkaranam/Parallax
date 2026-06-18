use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};

/// Assemble OCI edges from detail-fetched references. Inputs:
/// - `subnet_vcn`: (subnet_ocid, vcn_ocid) pairs from GetSubnet,
/// - `kms`: (resource_ocid, kms_key_ocid) pairs from GetVolume/GetDatabase,
/// - `instance_subnet`: (instance_ocid, subnet_ocid) pairs from GetVnic.
///
/// Edges are emitted only when BOTH endpoints are discovered resources.
pub fn build_oci_edges(
    resources: &[CanonicalResource],
    subnet_vcn: &[(String, String)],
    kms: &[(String, String)],
    instance_subnet: &[(String, String)],
) -> Vec<Edge> {
    let ids: std::collections::HashSet<&str> =
        resources.iter().map(|r| r.native_id.as_str()).collect();
    let key_ids: std::collections::HashSet<&str> = resources
        .iter()
        .filter(|r| r.canonical_type == CanonicalType::KeyManagement)
        .map(|r| r.native_id.as_str())
        .collect();
    let mut edges = Vec::new();
    for (subnet, vcn) in subnet_vcn {
        if ids.contains(subnet.as_str()) && ids.contains(vcn.as_str()) {
            edges.push(Edge {
                from_native_id: subnet.clone(),
                to_native_id: vcn.clone(),
                edge_type: EdgeType::RoutesTo,
            });
        }
    }
    for (resource, key) in kms {
        if ids.contains(resource.as_str()) && key_ids.contains(key.as_str()) {
            edges.push(Edge {
                from_native_id: resource.clone(),
                to_native_id: key.clone(),
                edge_type: EdgeType::EncryptsWith,
            });
        }
    }
    for (instance, subnet) in instance_subnet {
        if ids.contains(instance.as_str()) && ids.contains(subnet.as_str()) {
            edges.push(Edge {
                from_native_id: instance.clone(),
                to_native_id: subnet.clone(),
                edge_type: EdgeType::RoutesTo,
            });
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ResourceState;

    fn r(ct: CanonicalType, nid: &str) -> CanonicalResource {
        CanonicalResource {
            canonical_type: ct,
            provider: "oci".into(),
            native_id: nid.into(),
            account_id: "c".into(),
            region: "us-ashburn-1".into(),
            name: nid.into(),
            properties: serde_json::json!({}),
            snapshot_id: String::new(),
            state: ResourceState::Active,
            discovered_at: String::new(),
        }
    }

    #[test]
    fn emits_subnet_routes_to_vcn_when_both_present() {
        let resources = vec![
            r(CanonicalType::VirtualNetwork, "ocid.subnet.1"),
            r(CanonicalType::VirtualNetwork, "ocid.vcn.1"),
        ];
        let edges = build_oci_edges(
            &resources,
            &[("ocid.subnet.1".into(), "ocid.vcn.1".into())],
            &[],
            &[],
        );
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
        assert_eq!(edges[0].to_native_id, "ocid.vcn.1");
    }

    #[test]
    fn emits_encrypts_with_only_to_discovered_key() {
        let resources = vec![
            r(CanonicalType::RelationalDb, "ocid.db.1"),
            r(CanonicalType::KeyManagement, "ocid.key.1"),
        ];
        // db->key.1 is discovered (emitted); db->key.2 is not (dropped).
        let kms = vec![
            ("ocid.db.1".into(), "ocid.key.1".into()),
            ("ocid.db.1".into(), "ocid.key.2".into()),
        ];
        let edges = build_oci_edges(&resources, &[], &kms, &[]);
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].edge_type, EdgeType::EncryptsWith);
        assert_eq!(edges[0].to_native_id, "ocid.key.1");
    }

    #[test]
    fn drops_dangling_subnet_reference() {
        let resources = vec![r(CanonicalType::VirtualNetwork, "ocid.subnet.1")];
        let edges = build_oci_edges(
            &resources,
            &[("ocid.subnet.1".into(), "ocid.vcn.MISSING".into())],
            &[],
            &[],
        );
        assert!(edges.is_empty());
    }

    #[test]
    fn emits_instance_routes_to_subnet_when_both_present() {
        let resources = vec![
            r(CanonicalType::VirtualMachine, "ocid.inst.1"),
            r(CanonicalType::VirtualNetwork, "ocid.subnet.1"),
        ];
        let edges = build_oci_edges(
            &resources,
            &[],
            &[],
            &[("ocid.inst.1".into(), "ocid.subnet.1".into())],
        );
        assert_eq!(edges.len(), 1);
        assert_eq!(edges[0].edge_type, EdgeType::RoutesTo);
        assert_eq!(edges[0].to_native_id, "ocid.subnet.1");
    }
}
