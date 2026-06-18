use aws_config::{BehaviorVersion, Region, SdkConfig};

use crate::scope::{AccountTarget, CredentialStrategy};

/// Lazily-built per-account AWS service clients.
/// `endpoint_url` override points every client at an emulator
/// (Floci/LocalStack-compatible). When set, the S3 client is additionally
/// built with `force_path_style(true)`.
#[derive(Clone)]
pub struct AwsClients {
    pub(crate) config: SdkConfig,
    endpoint_was_overridden: bool,
}

impl AwsClients {
    /// Clients pointed at an AWS-compatible emulator, using static throwaway
    /// credentials (emulators ignore them). Always sets the endpoint override,
    /// so S3 uses path-style addressing.
    pub async fn for_emulator(endpoint: &str, region: &str) -> Self {
        let creds =
            aws_sdk_s3::config::Credentials::new("test", "test", None, None, "parallax-emulator");
        let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(region.to_string()))
            .endpoint_url(endpoint)
            .credentials_provider(creds)
            .load()
            .await;
        Self {
            config,
            endpoint_was_overridden: true,
        }
    }

    pub async fn for_account(
        account: &AccountTarget,
        region: &str,
        endpoint_url: Option<&str>,
    ) -> Self {
        let region_val = Region::new(region.to_string());

        let mut loader = aws_config::defaults(BehaviorVersion::latest()).region(region_val.clone());
        if let Some(url) = endpoint_url {
            loader = loader.endpoint_url(url);
        }
        let base = loader.load().await;

        let config = match &account.credential_strategy {
            CredentialStrategy::Ambient => base,
            CredentialStrategy::AssumeRole { role_arn } => {
                let provider = aws_config::sts::AssumeRoleProvider::builder(role_arn)
                    .session_name("parallax-discovery")
                    .configure(&base)
                    .build()
                    .await;
                let mut inner = aws_config::defaults(BehaviorVersion::latest())
                    .region(region_val)
                    .credentials_provider(provider);
                if let Some(url) = endpoint_url {
                    inner = inner.endpoint_url(url);
                }
                inner.load().await
            }
        };

        Self {
            config,
            endpoint_was_overridden: endpoint_url.is_some(),
        }
    }

    pub fn ec2(&self) -> aws_sdk_ec2::Client {
        aws_sdk_ec2::Client::new(&self.config)
    }

    pub fn s3(&self) -> aws_sdk_s3::Client {
        if self.endpoint_was_overridden {
            let s3_config = aws_sdk_s3::config::Builder::from(&self.config)
                .force_path_style(true)
                .build();
            aws_sdk_s3::Client::from_conf(s3_config)
        } else {
            aws_sdk_s3::Client::new(&self.config)
        }
    }

    pub fn rds(&self) -> aws_sdk_rds::Client {
        aws_sdk_rds::Client::new(&self.config)
    }

    pub fn dynamodb(&self) -> aws_sdk_dynamodb::Client {
        aws_sdk_dynamodb::Client::new(&self.config)
    }

    pub fn lambda(&self) -> aws_sdk_lambda::Client {
        aws_sdk_lambda::Client::new(&self.config)
    }

    pub fn sqs(&self) -> aws_sdk_sqs::Client {
        aws_sdk_sqs::Client::new(&self.config)
    }

    pub fn sns(&self) -> aws_sdk_sns::Client {
        aws_sdk_sns::Client::new(&self.config)
    }

    pub fn eks(&self) -> aws_sdk_eks::Client {
        aws_sdk_eks::Client::new(&self.config)
    }

    pub fn elbv2(&self) -> aws_sdk_elasticloadbalancingv2::Client {
        aws_sdk_elasticloadbalancingv2::Client::new(&self.config)
    }

    pub fn cloudfront(&self) -> aws_sdk_cloudfront::Client {
        aws_sdk_cloudfront::Client::new(&self.config)
    }

    pub fn route53(&self) -> aws_sdk_route53::Client {
        aws_sdk_route53::Client::new(&self.config)
    }

    pub fn iam(&self) -> aws_sdk_iam::Client {
        aws_sdk_iam::Client::new(&self.config)
    }

    pub fn secretsmanager(&self) -> aws_sdk_secretsmanager::Client {
        aws_sdk_secretsmanager::Client::new(&self.config)
    }

    pub fn kms(&self) -> aws_sdk_kms::Client {
        aws_sdk_kms::Client::new(&self.config)
    }

    pub fn wafv2(&self) -> aws_sdk_wafv2::Client {
        aws_sdk_wafv2::Client::new(&self.config)
    }

    pub fn cloudwatch(&self) -> aws_sdk_cloudwatch::Client {
        aws_sdk_cloudwatch::Client::new(&self.config)
    }

    pub fn elasticache(&self) -> aws_sdk_elasticache::Client {
        aws_sdk_elasticache::Client::new(&self.config)
    }

    pub fn appmesh(&self) -> aws_sdk_appmesh::Client {
        aws_sdk_appmesh::Client::new(&self.config)
    }

    pub fn redshift(&self) -> aws_sdk_redshift::Client {
        aws_sdk_redshift::Client::new(&self.config)
    }

    pub fn sagemaker(&self) -> aws_sdk_sagemaker::Client {
        aws_sdk_sagemaker::Client::new(&self.config)
    }

    pub fn sts(&self) -> aws_sdk_sts::Client {
        aws_sdk_sts::Client::new(&self.config)
    }
}
