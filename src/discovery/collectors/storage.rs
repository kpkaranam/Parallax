use aws_sdk_s3::error::ProvideErrorMetadata as _;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType};
use crate::scope::AccountTarget;

pub struct StorageCollector;

pub fn map_bucket(name: &str, account_id: &str, region: &str) -> CanonicalResource {
    resource(
        CanonicalType::ObjectStorage,
        format!("arn:aws:s3:::{name}"),
        name,
        account_id,
        region,
        serde_json::json!({}),
    )
}

#[async_trait::async_trait]
impl Collector for StorageCollector {
    fn name(&self) -> &'static str {
        "storage"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let s3 = clients.s3();
        let resp = s3.list_buckets().send().await.map_err(|e| {
            classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
        })?;
        let mut out = CollectorOutput::default();
        for b in resp.buckets() {
            if let Some(name) = b.name() {
                out.resources
                    .push(map_bucket(name, &account.account_id, region));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CanonicalType;

    #[test]
    fn bucket_maps_to_object_storage() {
        let r = map_bucket("my-bucket", "111111111111", "us-east-1");
        assert_eq!(r.canonical_type, CanonicalType::ObjectStorage);
        assert_eq!(r.native_id, "arn:aws:s3:::my-bucket");
        assert_eq!(r.name, "my-bucket");
    }
}
