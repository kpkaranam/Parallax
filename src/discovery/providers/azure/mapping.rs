use crate::model::{CanonicalResource, CanonicalType, ResourceState};

/// The Azure service registry: Azure Resource Graph `type` → CanonicalType.
/// Matching is case-insensitive. Adding an Azure service = add one row here.
pub fn canonical_for_azure_type(resource_type: &str) -> Option<CanonicalType> {
    use CanonicalType::*;
    Some(match resource_type.to_ascii_lowercase().as_str() {
        "microsoft.compute/virtualmachines" => VirtualMachine,
        "microsoft.network/virtualnetworks" => VirtualNetwork,
        "microsoft.network/virtualnetworks/subnets" => VirtualNetwork,
        "microsoft.network/loadbalancers" => LoadBalancer,
        "microsoft.network/applicationgateways" => LoadBalancer,
        "microsoft.containerservice/managedclusters" => ContainerCluster,
        "microsoft.web/sites" => ServerlessFunction,
        "microsoft.storage/storageaccounts" => ObjectStorage,
        "microsoft.sql/servers/databases" => RelationalDb,
        "microsoft.dbforpostgresql/flexibleservers" => RelationalDb,
        "microsoft.documentdb/databaseaccounts" => NoSqlDb,
        "microsoft.cache/redis" => Cache,
        "microsoft.servicebus/namespaces" => MessageQueue,
        "microsoft.eventhub/namespaces" => MessageQueue,
        "microsoft.network/dnszones" => Dns,
        "microsoft.keyvault/vaults" => KeyManagement,
        "microsoft.managedidentity/userassignedidentities" => Iam,
        "microsoft.cdn/profiles" => Cdn,
        "microsoft.network/frontdoors" => Cdn,
        "microsoft.network/firewallpolicies" => Waf,
        "microsoft.insights/components" => Monitoring,
        "microsoft.synapse/workspaces" => DataWarehouse,
        "microsoft.machinelearningservices/workspaces" => MlPlatform,
        _ => return None,
    })
}

/// Whether an Azure relational/cache resource is zone-redundant (multi-AZ).
fn azure_multi_az(resource_type: &str, row: &serde_json::Value) -> bool {
    let props = row.get("properties");
    match resource_type.to_ascii_lowercase().as_str() {
        "microsoft.dbforpostgresql/flexibleservers" | "microsoft.dbformysql/flexibleservers" => {
            props
                .and_then(|p| p.pointer("/highAvailability/mode"))
                .and_then(|v| v.as_str())
                .map(|m| m.eq_ignore_ascii_case("ZoneRedundant"))
                .unwrap_or(false)
        }
        "microsoft.sql/servers/databases" => props
            .and_then(|p| p.get("zoneRedundant"))
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        "microsoft.cache/redis" => row
            .get("zones")
            .and_then(|z| z.as_array())
            .map(|a| a.len() > 1)
            .unwrap_or(false),
        _ => false,
    }
}

/// Map one Azure Resource Graph row to a CanonicalResource. Returns None if the
/// `type` isn't mapped. Engine-stamped fields (snapshot_id, discovered_at) left blank.
pub fn map_resource(row: &serde_json::Value, subscription_id: &str) -> Option<CanonicalResource> {
    let resource_type = row.get("type")?.as_str()?;
    let canonical_type = canonical_for_azure_type(resource_type)?;
    let native_id = row.get("id")?.as_str()?.to_string();
    let name = row
        .get("name")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            native_id
                .rsplit('/')
                .next()
                .unwrap_or(&native_id)
                .to_string()
        });
    let region = row
        .get("location")
        .and_then(|v| v.as_str())
        .unwrap_or("global")
        .to_string();
    let mut properties = serde_json::Map::new();
    properties.insert(
        "resource_type".into(),
        serde_json::Value::String(resource_type.to_string()),
    );
    if let Some(rg) = row.get("resourceGroup").and_then(|v| v.as_str()) {
        properties.insert(
            "resource_group".into(),
            serde_json::Value::String(rg.to_string()),
        );
    }
    if let Some(identity) = row.get("identity") {
        if !identity.is_null() {
            properties.insert("identity".into(), identity.clone());
        }
    }
    if let Some(props) = row.get("properties") {
        if !props.is_null() {
            properties.insert("properties".into(), props.clone());
        }
    }
    // Zone-redundancy hint for relational/cache types (read by the simulation).
    if matches!(
        canonical_type,
        CanonicalType::RelationalDb | CanonicalType::Cache
    ) {
        properties.insert(
            "multi_az".into(),
            serde_json::Value::Bool(azure_multi_az(resource_type, row)),
        );
    }
    Some(CanonicalResource {
        canonical_type,
        provider: "azure".into(),
        native_id,
        account_id: subscription_id.to_string(),
        region,
        name,
        properties: serde_json::Value::Object(properties),
        snapshot_id: String::new(),
        state: ResourceState::Active,
        discovered_at: String::new(),
    })
}
