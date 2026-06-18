use async_trait::async_trait;

use crate::discovery::AwsClients;
use crate::materialize::{EmulatorError, EmulatorProvider, Support};
use crate::model::CanonicalType;

/// An AWS-compatible local emulator (Floci, or any LocalStack-compatible
/// endpoint). Parallax speaks only the AWS API to it.
pub struct FlociProvider {
    endpoint: String,
    region: String,
}

impl FlociProvider {
    pub fn new(endpoint: impl Into<String>, region: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            region: region.into(),
        }
    }
}

#[async_trait]
impl EmulatorProvider for FlociProvider {
    fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn region(&self) -> &str {
        &self.region
    }

    fn supports(&self, canonical_type: CanonicalType) -> Support {
        match canonical_type {
            CanonicalType::ObjectStorage
            | CanonicalType::MessageQueue
            | CanonicalType::NoSqlDb
            | CanonicalType::VirtualNetwork => Support::Full,
            CanonicalType::RelationalDb => Support::Approximate,
            _ => Support::Unsupported,
        }
    }

    async fn ensure_running(&self) -> Result<(), EmulatorError> {
        // Cheap reachability probe: STS get-caller-identity round-trips on any
        // AWS-compatible emulator without real credentials.
        let clients = AwsClients::for_emulator(&self.endpoint, &self.region).await;
        clients
            .sts()
            .get_caller_identity()
            .send()
            .await
            .map(|_| ())
            .map_err(|e| EmulatorError::Unreachable {
                endpoint: self.endpoint.clone(),
                reason: e.to_string(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materialize::Support;
    use crate::model::CanonicalType;

    #[test]
    fn full_support_for_artifact_free_types() {
        let p = FlociProvider::new("http://localhost:4566", "us-east-1");
        assert_eq!(p.supports(CanonicalType::ObjectStorage), Support::Full);
        assert_eq!(p.supports(CanonicalType::MessageQueue), Support::Full);
        assert_eq!(p.supports(CanonicalType::NoSqlDb), Support::Full);
        assert_eq!(p.supports(CanonicalType::VirtualNetwork), Support::Full);
    }

    #[test]
    fn rds_is_approximate() {
        let p = FlociProvider::new("http://localhost:4566", "us-east-1");
        assert_eq!(
            p.supports(CanonicalType::RelationalDb),
            Support::Approximate
        );
    }

    #[test]
    fn artifact_and_unsupported_types_are_unsupported() {
        let p = FlociProvider::new("http://localhost:4566", "us-east-1");
        for ct in [
            CanonicalType::VirtualMachine,
            CanonicalType::ServerlessFunction,
            CanonicalType::ContainerCluster,
            CanonicalType::Cdn,
            CanonicalType::Dns,
            CanonicalType::Iam,
            CanonicalType::KeyManagement,
            CanonicalType::MlPlatform,
        ] {
            assert_eq!(p.supports(ct), Support::Unsupported, "{ct:?}");
        }
    }

    #[test]
    fn endpoint_is_exposed() {
        let p = FlociProvider::new("http://localhost:4566", "us-east-1");
        assert_eq!(p.endpoint(), "http://localhost:4566");
    }
}
