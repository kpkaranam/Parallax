use parallax::discovery::providers::azure::mapping::{canonical_for_azure_type, map_resource};
use parallax::model::CanonicalType;

#[test]
fn maps_known_resource_types() {
    assert_eq!(
        canonical_for_azure_type("Microsoft.Compute/virtualMachines"),
        Some(CanonicalType::VirtualMachine)
    );
    assert_eq!(
        canonical_for_azure_type("microsoft.storage/storageaccounts"),
        Some(CanonicalType::ObjectStorage)
    );
    assert_eq!(
        canonical_for_azure_type("Microsoft.DocumentDB/databaseAccounts"),
        Some(CanonicalType::NoSqlDb)
    );
    assert_eq!(
        canonical_for_azure_type("Microsoft.KeyVault/vaults"),
        Some(CanonicalType::KeyManagement)
    );
    assert_eq!(canonical_for_azure_type("Microsoft.Foo/bars"), None);
}

#[test]
fn maps_an_arg_row_to_a_canonical_resource() {
    let row = serde_json::json!({
        "id": "/subscriptions/sub-1/resourceGroups/rg1/providers/Microsoft.Storage/storageAccounts/acct1",
        "name": "acct1",
        "type": "Microsoft.Storage/storageAccounts",
        "location": "eastus",
        "resourceGroup": "rg1",
        "subscriptionId": "sub-1",
        "identity": serde_json::Value::Null,
        "properties": { "encryption": { "keyVaultProperties": {} } }
    });
    let r = map_resource(&row, "sub-1").unwrap();
    assert_eq!(r.canonical_type, CanonicalType::ObjectStorage);
    assert_eq!(r.provider, "azure");
    assert_eq!(r.account_id, "sub-1");
    assert_eq!(r.name, "acct1");
    assert_eq!(r.region, "eastus");
    assert_eq!(
        r.native_id,
        "/subscriptions/sub-1/resourceGroups/rg1/providers/Microsoft.Storage/storageAccounts/acct1"
    );
    assert_eq!(
        r.properties.get("resource_type").and_then(|v| v.as_str()),
        Some("Microsoft.Storage/storageAccounts")
    );
}

#[test]
fn skips_unmapped_resource_types() {
    let row = serde_json::json!({ "id": "/x/y", "name": "y", "type": "Microsoft.Foo/bars" });
    assert!(map_resource(&row, "sub-1").is_none());
}

#[test]
fn postgres_flexible_server_multi_az_from_ha_mode() {
    let row = serde_json::json!({
        "id": "/subscriptions/s/resourceGroups/rg/providers/Microsoft.DBforPostgreSQL/flexibleServers/pg1",
        "name": "pg1", "type": "Microsoft.DBforPostgreSQL/flexibleServers", "location": "eastus",
        "properties": { "highAvailability": { "mode": "ZoneRedundant" } }
    });
    let r = map_resource(&row, "s").unwrap();
    assert_eq!(r.canonical_type, CanonicalType::RelationalDb);
    assert_eq!(r.properties["multi_az"], true);
}

#[test]
fn sql_database_multi_az_from_zone_redundant() {
    let row = serde_json::json!({
        "id": "/subscriptions/s/.../Microsoft.Sql/servers/srv/databases/db1",
        "name": "db1", "type": "Microsoft.Sql/servers/databases", "location": "eastus",
        "properties": { "zoneRedundant": true }
    });
    assert_eq!(
        map_resource(&row, "s").unwrap().properties["multi_az"],
        true
    );
}

#[test]
fn redis_multi_az_from_zones() {
    let row = serde_json::json!({
        "id": "/subscriptions/s/.../Microsoft.Cache/Redis/r1",
        "name": "r1", "type": "Microsoft.Cache/Redis", "location": "eastus",
        "zones": ["1", "2"]
    });
    assert_eq!(
        map_resource(&row, "s").unwrap().properties["multi_az"],
        true
    );
}

#[test]
fn relational_without_ha_is_not_multi_az() {
    let row = serde_json::json!({
        "id": "/subscriptions/s/.../Microsoft.Sql/servers/srv/databases/db2",
        "name": "db2", "type": "Microsoft.Sql/servers/databases", "location": "eastus",
        "properties": {}
    });
    assert_eq!(
        map_resource(&row, "s").unwrap().properties["multi_az"],
        false
    );
}

#[test]
fn non_relational_has_no_multi_az_key() {
    let row = serde_json::json!({
        "id": "/subscriptions/s/.../Microsoft.Storage/storageAccounts/sa1",
        "name": "sa1", "type": "Microsoft.Storage/storageAccounts", "location": "eastus"
    });
    assert!(map_resource(&row, "s")
        .unwrap()
        .properties
        .get("multi_az")
        .is_none());
}
