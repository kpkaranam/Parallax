pub mod compute;
pub mod compute_infra;
pub mod database;
pub mod edge_network;
pub mod messaging;
pub mod network;
pub mod ops;
pub mod security;
pub mod storage;

use crate::model::{CanonicalResource, CanonicalType, ResourceState};

/// Build a resource with engine-stamped fields left blank.
pub(crate) fn resource(
    canonical_type: CanonicalType,
    native_id: impl Into<String>,
    name: impl Into<String>,
    account_id: &str,
    region: &str,
    properties: serde_json::Value,
) -> CanonicalResource {
    CanonicalResource {
        canonical_type,
        provider: "aws".into(),
        native_id: native_id.into(),
        account_id: account_id.into(),
        region: region.into(),
        name: name.into(),
        properties,
        snapshot_id: String::new(),
        state: ResourceState::Active,
        discovered_at: String::new(),
    }
}

/// Standard list of all M2b collectors.
pub fn default_collectors() -> Vec<Box<dyn crate::discovery::Collector>> {
    vec![
        Box::new(network::NetworkCollector),
        Box::new(storage::StorageCollector),
        Box::new(database::DatabaseCollector),
        Box::new(compute::ComputeCollector),
        Box::new(compute_infra::ComputeInfraCollector),
        Box::new(edge_network::EdgeNetworkCollector),
        Box::new(messaging::MessagingCollector),
        Box::new(security::SecurityCollector),
        Box::new(ops::OpsCollector),
    ]
}
