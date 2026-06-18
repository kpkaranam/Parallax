pub mod client;
pub mod edges;
pub mod mapping;

use std::sync::Arc;

use async_trait::async_trait;

use crate::discovery::provider::{AccountCollection, CloudProvider};
use crate::discovery::CollectorResult;
use crate::model::{CanonicalResource, CanonicalType, Edge};
use crate::scope::AccountTarget;
use client::OciApi;

pub struct OciProvider {
    api: Arc<dyn OciApi>,
    region: String,
}

impl OciProvider {
    pub fn new(api: Arc<dyn OciApi>, region: String) -> Self {
        Self { api, region }
    }

    /// Detail-fetch the subnet→VCN, resource→key, and instance→subnet references
    /// for this run's resources.
    #[allow(clippy::type_complexity)]
    async fn fetch_references(
        &self,
        resources: &[CanonicalResource],
    ) -> (
        Vec<(String, String)>,
        Vec<(String, String)>,
        Vec<(String, String)>,
        Vec<(String, bool)>,
    ) {
        let mut subnet_vcn = Vec::new();
        let mut kms = Vec::new();
        let mut instance_subnet = Vec::new();
        let mut multi_az = Vec::new();
        for r in resources {
            let rtype = r
                .properties
                .get("resource_type")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if rtype.eq_ignore_ascii_case("AutonomousDatabase")
                || rtype.eq_ignore_ascii_case("RedisCluster")
            {
                if let Ok(Some(mz)) = self.api.get_resource_multi_az(rtype, &r.native_id).await {
                    multi_az.push((r.native_id.clone(), mz));
                }
            }
            if rtype.eq_ignore_ascii_case("subnet") {
                if let Ok(Some(vcn)) = self.api.get_subnet_vcn(&r.native_id).await {
                    subnet_vcn.push((r.native_id.clone(), vcn));
                }
            } else if r.canonical_type == CanonicalType::ObjectStorage {
                if let Ok(Some(key)) = self.api.get_bucket_kms_key(&r.name).await {
                    kms.push((r.native_id.clone(), key));
                }
            } else if matches!(r.canonical_type, CanonicalType::RelationalDb)
                || rtype.eq_ignore_ascii_case("bootvolume")
                || rtype.eq_ignore_ascii_case("volume")
                || rtype.eq_ignore_ascii_case("blockvolume")
            {
                if let Ok(Some(key)) = self.api.get_kms_key_id(rtype, &r.native_id).await {
                    kms.push((r.native_id.clone(), key));
                }
            } else if matches!(r.canonical_type, CanonicalType::VirtualMachine)
                || rtype.eq_ignore_ascii_case("instance")
            {
                if let Ok(Some(subnet)) = self
                    .api
                    .get_instance_subnet(&r.account_id, &r.native_id)
                    .await
                {
                    instance_subnet.push((r.native_id.clone(), subnet));
                }
            }
        }
        (subnet_vcn, kms, instance_subnet, multi_az)
    }
}

#[async_trait]
impl CloudProvider for OciProvider {
    fn id(&self) -> &str {
        "oci"
    }

    async fn collect_account(
        &self,
        target: &AccountTarget,
        _region: &str,
        _endpoint_url: Option<&str>,
    ) -> AccountCollection {
        match self.api.search_resources(&target.account_id).await {
            Ok(summaries) => {
                let mut resources: Vec<CanonicalResource> = summaries
                    .iter()
                    .filter_map(|s| mapping::map_resource(s, &target.account_id, &self.region))
                    .collect();
                let (subnet_vcn, kms, instance_subnet, multi_az) =
                    self.fetch_references(&resources).await;
                for (id, mz) in &multi_az {
                    if let Some(r) = resources.iter_mut().find(|r| &r.native_id == id) {
                        if let serde_json::Value::Object(m) = &mut r.properties {
                            m.insert("multi_az".into(), serde_json::Value::Bool(*mz));
                        }
                    }
                }
                let edges = edges::build_oci_edges(&resources, &subnet_vcn, &kms, &instance_subnet);
                AccountCollection {
                    collector_results: vec![CollectorResult {
                        account_id: target.account_id.clone(),
                        collector: "resource_search".into(),
                        resources: resources.len(),
                        edges: edges.len(),
                        error: None,
                        error_kind: None,
                    }],
                    resources,
                    edges,
                    failed: false,
                }
            }
            Err(e) => AccountCollection {
                collector_results: vec![CollectorResult {
                    account_id: target.account_id.clone(),
                    collector: "resource_search".into(),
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

    fn infer_edges(&self, _resources: &[CanonicalResource]) -> Vec<Edge> {
        Vec::new() // OCI edges come from the detail-fetch pass in collect_account
    }
}

#[cfg(test)]
mod provider_tests {
    use super::*;
    use crate::scope::CredentialStrategy;

    struct FakeApi;
    #[async_trait]
    impl OciApi for FakeApi {
        async fn search_resources(
            &self,
            _c: &str,
        ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
            Ok(vec![
                serde_json::json!({ "resourceType": "Subnet", "identifier": "ocid.subnet.1", "displayName": "sub1" }),
                serde_json::json!({ "resourceType": "Vcn", "identifier": "ocid.vcn.1", "displayName": "vcn1" }),
                serde_json::json!({ "resourceType": "Nope", "identifier": "ocid.x", "displayName": "x" }),
            ])
        }
        async fn list_compartments(
            &self,
            _r: &str,
        ) -> Result<Vec<String>, crate::discovery::CollectorError> {
            Ok(vec!["ocid.compartment.1".into()])
        }
        async fn get_subnet_vcn(
            &self,
            _s: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(Some("ocid.vcn.1".into()))
        }
        async fn get_kms_key_id(
            &self,
            _t: &str,
            _o: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_bucket_kms_key(
            &self,
            _b: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_instance_subnet(
            &self,
            _c: &str,
            _i: &str,
        ) -> Result<Option<String>, crate::discovery::CollectorError> {
            Ok(None)
        }
        async fn get_resource_multi_az(
            &self,
            _t: &str,
            _o: &str,
        ) -> Result<Option<bool>, crate::discovery::CollectorError> {
            Ok(None)
        }
    }

    #[tokio::test]
    async fn collect_account_maps_and_links_subnet() {
        let p = OciProvider::new(Arc::new(FakeApi), "us-ashburn-1".into());
        let target = AccountTarget {
            account_id: "ocid.compartment.1".into(),
            name: "c".into(),
            org_path: "".into(),
            credential_strategy: CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "global", None).await;
        assert_eq!(c.resources.len(), 2); // Subnet + Vcn (Nope skipped)
        assert_eq!(c.resources[0].provider, "oci");
        assert_eq!(c.collector_results[0].collector, "resource_search");
        assert_eq!(c.edges.len(), 1); // subnet ROUTES_TO vcn
        assert!(!c.failed);
    }

    #[tokio::test]
    async fn collect_account_links_bucket_to_key() {
        struct BucketApi;
        #[async_trait]
        impl OciApi for BucketApi {
            async fn search_resources(
                &self,
                _c: &str,
            ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
                Ok(vec![
                    serde_json::json!({ "resourceType": "Bucket", "identifier": "ocid.bucket.1", "displayName": "logs" }),
                    serde_json::json!({ "resourceType": "Vault", "identifier": "ocid.key.1", "displayName": "kv" }),
                ])
            }
            async fn list_compartments(
                &self,
                _r: &str,
            ) -> Result<Vec<String>, crate::discovery::CollectorError> {
                Ok(vec![])
            }
            async fn get_subnet_vcn(
                &self,
                _s: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_kms_key_id(
                &self,
                _t: &str,
                _o: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_bucket_kms_key(
                &self,
                _b: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(Some("ocid.key.1".into()))
            }
            async fn get_instance_subnet(
                &self,
                _c: &str,
                _i: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_resource_multi_az(
                &self,
                _t: &str,
                _o: &str,
            ) -> Result<Option<bool>, crate::discovery::CollectorError> {
                Ok(None)
            }
        }
        let p = OciProvider::new(Arc::new(BucketApi), "us-ashburn-1".into());
        let target = AccountTarget {
            account_id: "c".into(),
            name: "c".into(),
            org_path: "".into(),
            credential_strategy: CredentialStrategy::Ambient,
        };
        let c = p.collect_account(&target, "global", None).await;
        assert!(c.edges.iter().any(|e| e.from_native_id == "ocid.bucket.1"
            && e.to_native_id == "ocid.key.1"
            && e.edge_type == crate::model::EdgeType::EncryptsWith));
    }

    #[tokio::test]
    async fn collect_account_stamps_multi_az_for_data_guard_adb() {
        struct AdbApi;
        #[async_trait]
        impl OciApi for AdbApi {
            async fn search_resources(
                &self,
                _c: &str,
            ) -> Result<Vec<serde_json::Value>, crate::discovery::CollectorError> {
                Ok(vec![
                    serde_json::json!({ "resourceType": "AutonomousDatabase", "identifier": "ocid.adb.1", "displayName": "adb1" }),
                ])
            }
            async fn list_compartments(
                &self,
                _r: &str,
            ) -> Result<Vec<String>, crate::discovery::CollectorError> {
                Ok(vec![])
            }
            async fn get_subnet_vcn(
                &self,
                _s: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_kms_key_id(
                &self,
                _t: &str,
                _o: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_bucket_kms_key(
                &self,
                _b: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_instance_subnet(
                &self,
                _c: &str,
                _i: &str,
            ) -> Result<Option<String>, crate::discovery::CollectorError> {
                Ok(None)
            }
            async fn get_resource_multi_az(
                &self,
                _t: &str,
                _o: &str,
            ) -> Result<Option<bool>, crate::discovery::CollectorError> {
                Ok(Some(true))
            }
        }
        let p = OciProvider::new(Arc::new(AdbApi), "us-ashburn-1".into());
        let target = AccountTarget {
            account_id: "c".into(),
            name: "c".into(),
            org_path: "".into(),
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
}
