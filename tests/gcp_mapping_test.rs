use parallax::discovery::providers::gcp::mapping::{canonical_for_asset_type, map_asset};
use parallax::model::CanonicalType;

#[test]
fn maps_known_asset_types() {
    assert_eq!(
        canonical_for_asset_type("compute.googleapis.com/Instance"),
        Some(CanonicalType::VirtualMachine)
    );
    assert_eq!(
        canonical_for_asset_type("storage.googleapis.com/Bucket"),
        Some(CanonicalType::ObjectStorage)
    );
    assert_eq!(
        canonical_for_asset_type("sqladmin.googleapis.com/Instance"),
        Some(CanonicalType::RelationalDb)
    );
    assert_eq!(
        canonical_for_asset_type("pubsub.googleapis.com/Topic"),
        Some(CanonicalType::MessageQueue)
    );
    assert_eq!(
        canonical_for_asset_type("unknown.googleapis.com/Thing"),
        None
    );
}

#[test]
fn maps_an_asset_json_to_a_canonical_resource() {
    // shape of a Cloud Asset Inventory searchAllResources result item
    let asset = serde_json::json!({
        "name": "//storage.googleapis.com/projects/_/buckets/my-bucket",
        "assetType": "storage.googleapis.com/Bucket",
        "project": "projects/123",
        "displayName": "my-bucket",
        "location": "us-east1",
        "additionalAttributes": { "storageClass": "STANDARD" }
    });
    let r = map_asset(&asset, "proj-1").unwrap();
    assert_eq!(r.canonical_type, CanonicalType::ObjectStorage);
    assert_eq!(r.provider, "gcp");
    assert_eq!(r.account_id, "proj-1");
    assert_eq!(r.name, "my-bucket");
    assert_eq!(r.region, "us-east1");
    assert_eq!(
        r.native_id,
        "//storage.googleapis.com/projects/_/buckets/my-bucket"
    );
}

#[test]
fn skips_unmapped_asset_types() {
    let asset = serde_json::json!({ "name": "//x/y", "assetType": "unknown.googleapis.com/Thing" });
    assert!(map_asset(&asset, "proj-1").is_none());
}
