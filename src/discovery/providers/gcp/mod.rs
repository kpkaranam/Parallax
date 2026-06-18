pub mod client;
pub mod edges;
pub mod mapping;

use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::provider::{AccountCollection, CloudProvider};
use crate::discovery::CollectorResult;
use crate::model::{CanonicalResource, Edge};
use crate::scope::AccountTarget;
use client::GcpApi;

pub struct GcpProvider {
    api: Arc<dyn GcpApi>,
}

impl GcpProvider {
    pub fn new(api: Arc<dyn GcpApi>) -> Self {
        Self { api }
    }
}

/// Whether a GCP relational/cache resource is zone-redundant, from full
/// `listAssets` resource data.
fn gcp_multi_az(asset_type: &str, data: &serde_json::Value) -> bool {
    match asset_type {
        "sqladmin.googleapis.com/Instance" => data
            .pointer("/settings/availabilityType")
            .and_then(|v| v.as_str())
            .map(|a| a.eq_ignore_ascii_case("REGIONAL"))
            .unwrap_or(false),
        "redis.googleapis.com/Instance" => data
            .get("tier")
            .and_then(|v| v.as_str())
            .map(|t| t.eq_ignore_ascii_case("STANDARD_HA"))
            .unwrap_or(false),
        _ => false,
    }
}

#[async_trait]
impl CloudProvider for GcpProvider {
    fn id(&self) -> &str {
        "gcp"
    }

    async fn collect_account(
        &self,
        target: &AccountTarget,
        _region: &str,
        _endpoint_url: Option<&str>,
    ) -> AccountCollection {
        let scope = format!("projects/{}", target.account_id);
        match self.api.search_all_resources(&scope).await {
            Ok(assets) => {
                let mut resources: Vec<CanonicalResource> = assets
                    .iter()
                    .filter_map(|a| mapping::map_asset(a, &target.account_id))
                    .collect();

                // Redundancy enrichment: full resource data for Cloud SQL + Memorystore.
                if let Ok(detail) = self
                    .api
                    .list_resource_data(
                        &scope,
                        &[
                            "sqladmin.googleapis.com/Instance",
                            "redis.googleapis.com/Instance",
                        ],
                    )
                    .await
                {
                    let multi_az_by_name: std::collections::HashMap<String, bool> = detail
                        .iter()
                        .filter_map(|a| {
                            let name = a.get("name")?.as_str()?.to_string();
                            let asset_type =
                                a.get("assetType").and_then(|t| t.as_str()).unwrap_or("");
                            let data = a.get("resource").and_then(|r| r.get("data"))?;
                            Some((name, gcp_multi_az(asset_type, data)))
                        })
                        .collect();
                    for r in &mut resources {
                        if let Some(mz) = multi_az_by_name.get(&r.native_id) {
                            if let serde_json::Value::Object(m) = &mut r.properties {
                                m.insert("multi_az".into(), serde_json::Value::Bool(*mz));
                            }
                        }
                    }
                }

                AccountCollection {
                    collector_results: vec![CollectorResult {
                        account_id: target.account_id.clone(),
                        collector: "asset_inventory".into(),
                        resources: resources.len(),
                        edges: 0,
                        error: None,
                        error_kind: None,
                    }],
                    resources,
                    edges: Vec::new(),
                    failed: false,
                }
            }
            Err(e) => AccountCollection {
                collector_results: vec![CollectorResult {
                    account_id: target.account_id.clone(),
                    collector: "asset_inventory".into(),
                    resources: 0,
                    edges: 0,
                    error_kind: Some(e.kind_str().to_owned()),
                    error: Some(e.to_string()),
                }],
                resources: Vec::new(),
                edges: Vec::new(),
                failed: true,
            },
        }
    }

    fn infer_edges(&self, resources: &[CanonicalResource]) -> Vec<Edge> {
        edges::infer_gcp_edges(resources)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::CredentialStrategy;

    struct FakeApi(Vec<serde_json::Value>);
    #[async_trait]
    impl GcpApi for FakeApi {
        async fn search_all_resources(
            &self,
            _scope: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(self.0.clone())
        }
        async fn list_projects(
            &self,
            _scope: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(vec!["proj-1".into()])
        }
        async fn list_resource_data(
            &self,
            _scope: &str,
            _types: &[&str],
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn collect_account_maps_assets() {
        let api = Arc::new(FakeApi(vec![
            serde_json::json!({ "name": "//storage.googleapis.com/b1", "assetType": "storage.googleapis.com/Bucket", "displayName": "b1", "location": "us" }),
            serde_json::json!({ "name": "//x/y", "assetType": "unknown/Thing" }),
        ]));
        let p = GcpProvider::new(api);
        let target = AccountTarget {
            account_id: "proj-1".into(),
            name: "p".into(),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "global", None).await;
        assert_eq!(c.resources.len(), 1); // unmapped skipped
        assert_eq!(c.resources[0].provider, "gcp");
        assert_eq!(c.collector_results[0].collector, "asset_inventory");
        assert!(!c.failed);
    }

    #[tokio::test]
    async fn collect_account_stamps_multi_az_for_regional_cloudsql() {
        struct SqlApi;
        #[async_trait]
        impl GcpApi for SqlApi {
            async fn search_all_resources(
                &self,
                _s: &str,
            ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
                Ok(vec![serde_json::json!({
                    "name": "//cloudsql.googleapis.com/projects/p/instances/db1",
                    "assetType": "sqladmin.googleapis.com/Instance",
                    "displayName": "db1",
                    "location": "us-central1"
                })])
            }
            async fn list_projects(
                &self,
                _s: &str,
            ) -> Result<Vec<String>, crate::discovery::CollectorError> {
                Ok(vec![])
            }
            async fn list_resource_data(
                &self,
                _s: &str,
                _t: &[&str],
            ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
                Ok(vec![serde_json::json!({
                    "name": "//cloudsql.googleapis.com/projects/p/instances/db1",
                    "assetType": "sqladmin.googleapis.com/Instance",
                    "resource": { "data": { "settings": { "availabilityType": "REGIONAL" } } }
                })])
            }
        }
        let p = GcpProvider::new(Arc::new(SqlApi));
        let target = AccountTarget {
            account_id: "p".into(),
            name: "p".into(),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "global", None).await;
        let db = c
            .resources
            .iter()
            .find(|r| r.canonical_type == crate::model::CanonicalType::RelationalDb)
            .unwrap();
        assert_eq!(db.properties["multi_az"], true);
    }

    #[test]
    fn gcp_multi_az_matrix() {
        let regional = serde_json::json!({ "settings": { "availabilityType": "REGIONAL" } });
        assert!(gcp_multi_az("sqladmin.googleapis.com/Instance", &regional));

        let standard_ha = serde_json::json!({ "tier": "STANDARD_HA" });
        assert!(gcp_multi_az("redis.googleapis.com/Instance", &standard_ha));

        let zonal = serde_json::json!({ "settings": { "availabilityType": "ZONAL" } });
        assert!(!gcp_multi_az("sqladmin.googleapis.com/Instance", &zonal));
        let basic = serde_json::json!({ "tier": "BASIC" });
        assert!(!gcp_multi_az("redis.googleapis.com/Instance", &basic));
    }
}
