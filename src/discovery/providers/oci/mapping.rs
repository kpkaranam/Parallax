use crate::model::{CanonicalResource, CanonicalType, ResourceState};

/// The OCI service registry: Resource Search `resourceType` → CanonicalType.
/// Matching is case-insensitive. Adding an OCI service = add one row here.
pub fn canonical_for_oci_type(resource_type: &str) -> Option<CanonicalType> {
    use CanonicalType::*;
    Some(match resource_type.to_ascii_lowercase().as_str() {
        "instance" => VirtualMachine,
        "vcn" => VirtualNetwork,
        "subnet" => VirtualNetwork,
        "loadbalancer" => LoadBalancer,
        "cluster" => ContainerCluster,
        "functionsapplication" => ServerlessFunction,
        "bucket" => ObjectStorage,
        "database" => RelationalDb,
        "autonomousdatabase" => RelationalDb,
        "dbsystem" => RelationalDb,
        "nosqltable" => NoSqlDb,
        "rediscluster" => Cache,
        "stream" => MessageQueue,
        "queue" => MessageQueue,
        "onstopic" => MessageQueue,
        "dnszone" => Dns,
        "vault" => KeyManagement,
        "key" => KeyManagement,
        "dynamicresourcegroup" => Iam,
        "webappfirewall" => Waf,
        "loggroup" => Monitoring,
        "datascienceproject" => MlPlatform,
        _ => return None,
    })
}

/// Map one OCI ResourceSummary to a CanonicalResource. Returns None if unmapped.
/// `region` is the client's configured region (summaries omit per-resource region).
/// Engine-stamped fields (snapshot_id, discovered_at) left blank.
pub fn map_resource(
    summary: &serde_json::Value,
    compartment_id: &str,
    region: &str,
) -> Option<CanonicalResource> {
    let resource_type = summary.get("resourceType")?.as_str()?;
    let canonical_type = canonical_for_oci_type(resource_type)?;
    let native_id = summary.get("identifier")?.as_str()?.to_string();
    let name = summary
        .get("displayName")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            native_id
                .rsplit('.')
                .next()
                .unwrap_or(&native_id)
                .to_string()
        });
    let mut properties = serde_json::Map::new();
    properties.insert(
        "resource_type".into(),
        serde_json::Value::String(resource_type.to_string()),
    );
    if let Some(s) = summary.get("lifecycleState").and_then(|v| v.as_str()) {
        properties.insert(
            "lifecycle_state".into(),
            serde_json::Value::String(s.to_string()),
        );
    }
    if let Some(s) = summary.get("availabilityDomain").and_then(|v| v.as_str()) {
        properties.insert(
            "availability_domain".into(),
            serde_json::Value::String(s.to_string()),
        );
    }
    Some(CanonicalResource {
        canonical_type,
        provider: "oci".into(),
        native_id,
        account_id: compartment_id.to_string(),
        region: region.to_string(),
        name,
        properties: serde_json::Value::Object(properties),
        snapshot_id: String::new(),
        state: ResourceState::Active,
        discovered_at: String::new(),
    })
}
