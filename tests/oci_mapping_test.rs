use parallax::discovery::providers::oci::mapping::{canonical_for_oci_type, map_resource};
use parallax::model::CanonicalType;

#[test]
fn maps_known_resource_types() {
    assert_eq!(
        canonical_for_oci_type("Instance"),
        Some(CanonicalType::VirtualMachine)
    );
    assert_eq!(
        canonical_for_oci_type("Bucket"),
        Some(CanonicalType::ObjectStorage)
    );
    assert_eq!(
        canonical_for_oci_type("AutonomousDatabase"),
        Some(CanonicalType::RelationalDb)
    );
    assert_eq!(
        canonical_for_oci_type("Vault"),
        Some(CanonicalType::KeyManagement)
    );
    assert_eq!(canonical_for_oci_type("Nope"), None);
}

#[test]
fn maps_a_summary_to_a_canonical_resource() {
    let summary = serde_json::json!({
        "resourceType": "Instance",
        "identifier": "ocid1.instance.oc1..aaaa",
        "displayName": "web-1",
        "compartmentId": "ocid1.compartment.oc1..cccc",
        "availabilityDomain": "AD-1",
        "lifecycleState": "ACTIVE"
    });
    let r = map_resource(&summary, "ocid1.compartment.oc1..cccc", "us-ashburn-1").unwrap();
    assert_eq!(r.canonical_type, CanonicalType::VirtualMachine);
    assert_eq!(r.provider, "oci");
    assert_eq!(r.account_id, "ocid1.compartment.oc1..cccc");
    assert_eq!(r.name, "web-1");
    assert_eq!(r.region, "us-ashburn-1");
    assert_eq!(r.native_id, "ocid1.instance.oc1..aaaa");
    assert_eq!(
        r.properties.get("resource_type").and_then(|v| v.as_str()),
        Some("Instance")
    );
}

#[test]
fn skips_unmapped_types() {
    let summary =
        serde_json::json!({ "resourceType": "Nope", "identifier": "ocid1.x", "displayName": "x" });
    assert!(map_resource(&summary, "c", "r").is_none());
}
