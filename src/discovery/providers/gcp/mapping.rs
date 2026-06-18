use crate::model::{CanonicalResource, CanonicalType, ResourceState};

/// The GCP service registry: Cloud Asset Inventory assetType → CanonicalType.
/// Adding a GCP service = add one row here.
pub fn canonical_for_asset_type(asset_type: &str) -> Option<CanonicalType> {
    use CanonicalType::*;
    Some(match asset_type {
        "compute.googleapis.com/Instance" => VirtualMachine,
        "compute.googleapis.com/Network" => VirtualNetwork,
        "compute.googleapis.com/Subnetwork" => VirtualNetwork,
        "compute.googleapis.com/ForwardingRule" => LoadBalancer,
        "container.googleapis.com/Cluster" => ContainerCluster,
        "cloudfunctions.googleapis.com/Function" => ServerlessFunction,
        "run.googleapis.com/Service" => ServerlessFunction,
        "storage.googleapis.com/Bucket" => ObjectStorage,
        "sqladmin.googleapis.com/Instance" => RelationalDb,
        "bigtableadmin.googleapis.com/Instance" => NoSqlDb,
        "spanner.googleapis.com/Instance" => RelationalDb,
        "redis.googleapis.com/Instance" => Cache,
        "pubsub.googleapis.com/Topic" => MessageQueue,
        "pubsub.googleapis.com/Subscription" => MessageQueue,
        "dns.googleapis.com/ManagedZone" => Dns,
        "cloudkms.googleapis.com/CryptoKey" => KeyManagement,
        "secretmanager.googleapis.com/Secret" => SecretsManager,
        "iam.googleapis.com/ServiceAccount" => Iam,
        "bigquery.googleapis.com/Dataset" => DataWarehouse,
        "monitoring.googleapis.com/AlertPolicy" => Monitoring,
        _ => return None,
    })
}

/// Map one Cloud Asset Inventory `searchAllResources` result to a CanonicalResource.
/// Returns None if the assetType isn't mapped. Engine-stamped fields are left blank.
pub fn map_asset(asset: &serde_json::Value, project_id: &str) -> Option<CanonicalResource> {
    let asset_type = asset.get("assetType")?.as_str()?;
    let canonical_type = canonical_for_asset_type(asset_type)?;
    let native_id = asset.get("name")?.as_str()?.to_string();
    let name = asset
        .get("displayName")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            native_id
                .rsplit('/')
                .next()
                .unwrap_or(&native_id)
                .to_string()
        });
    let region = asset
        .get("location")
        .and_then(|v| v.as_str())
        .unwrap_or("global")
        .to_string();
    // Carry a few useful fields as properties (asset_type + any additionalAttributes).
    let mut properties = serde_json::Map::new();
    properties.insert(
        "asset_type".into(),
        serde_json::Value::String(asset_type.to_string()),
    );
    if let Some(extra) = asset
        .get("additionalAttributes")
        .and_then(|v| v.as_object())
    {
        for (k, v) in extra {
            properties.insert(k.clone(), v.clone());
        }
    }
    Some(CanonicalResource {
        canonical_type,
        provider: "gcp".into(),
        native_id,
        account_id: project_id.to_string(),
        region,
        name,
        properties: serde_json::Value::Object(properties),
        snapshot_id: String::new(),
        state: ResourceState::Active,
        discovered_at: String::new(),
    })
}
