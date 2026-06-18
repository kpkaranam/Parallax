use aws_sdk_lambda::error::ProvideErrorMetadata as _;
use aws_sdk_lambda::types::FunctionConfiguration;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct ComputeCollector;

/// Environment variable names whose values should be redacted.
/// Any env var whose NAME contains one of these substrings (case-insensitive)
/// has its value replaced with `"<redacted>"`.
const REDACT_ENV_NAME_SUBSTRINGS: &[&str] = &["SECRET", "PASSWORD", "TOKEN", "KEY"];

/// Returns true if the environment variable name warrants value redaction.
fn should_redact_env_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    REDACT_ENV_NAME_SUBSTRINGS
        .iter()
        .any(|sub| upper.contains(sub))
}

pub fn map_function(
    f: &FunctionConfiguration,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let name = f.function_name().unwrap_or_default();
    let arn = f.function_arn().unwrap_or(name);
    let role = f.role().unwrap_or_default();

    // Collect env vars, redacting sensitive values.
    let env: serde_json::Value = f
        .environment()
        .and_then(|e| e.variables())
        .map(|vars| {
            let map: serde_json::Map<String, serde_json::Value> = vars
                .iter()
                .map(|(k, v)| {
                    let value = if should_redact_env_name(k) {
                        "<redacted>".to_owned()
                    } else {
                        v.clone()
                    };
                    (k.clone(), serde_json::Value::String(value))
                })
                .collect();
            serde_json::Value::Object(map)
        })
        .unwrap_or(serde_json::Value::Object(Default::default()));

    let r = resource(
        CanonicalType::ServerlessFunction,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "runtime": f.runtime().map(|r| r.as_str()).unwrap_or_default(),
            "memory_mb": f.memory_size().unwrap_or(0),
            "timeout_s": f.timeout().unwrap_or(0),
            "role": role,
            "env": env,
        }),
    );
    let edge = f
        .vpc_config()
        .and_then(|v| v.vpc_id())
        .filter(|v| !v.is_empty())
        .map(|vpc| Edge {
            from_native_id: vpc.into(),
            to_native_id: arn.into(),
            edge_type: EdgeType::Contains,
        });
    (r, edge)
}

#[async_trait::async_trait]
impl Collector for ComputeCollector {
    fn name(&self) -> &'static str {
        "compute"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let lambda = clients.lambda();
        let mut out = CollectorOutput::default();
        let mut marker: Option<String> = None;
        loop {
            let resp = lambda
                .list_functions()
                .set_marker(marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;
            for f in resp.functions() {
                let (r, e) = map_function(f, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(e);
            }
            marker = resp.next_marker().map(str::to_owned);
            if marker.is_none() {
                break;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, EdgeType};

    #[test]
    fn function_maps_with_optional_vpc_edge() {
        let f = aws_sdk_lambda::types::FunctionConfiguration::builder()
            .function_name("checkout")
            .function_arn("arn:aws:lambda:us-east-1:111111111111:function:checkout")
            .runtime(aws_sdk_lambda::types::Runtime::Python312)
            .role("arn:aws:iam::111111111111:role/LambdaExecRole")
            .vpc_config(
                aws_sdk_lambda::types::VpcConfigResponse::builder()
                    .vpc_id("vpc-123")
                    .build(),
            )
            .build();
        let (r, edge) = map_function(&f, "111111111111", "us-east-1");
        assert_eq!(r.canonical_type, CanonicalType::ServerlessFunction);
        assert_eq!(r.name, "checkout");
        assert_eq!(
            r.properties["role"],
            "arn:aws:iam::111111111111:role/LambdaExecRole"
        );
        let edge = edge.unwrap();
        assert_eq!(edge.from_native_id, "vpc-123");
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn function_without_vpc_has_no_edge() {
        let f = aws_sdk_lambda::types::FunctionConfiguration::builder()
            .function_name("edge-fn")
            .function_arn("arn:aws:lambda:us-east-1:111111111111:function:edge-fn")
            .build();
        let (_, edge) = map_function(&f, "111111111111", "us-east-1");
        assert!(edge.is_none());
    }

    #[test]
    fn function_stores_env_vars_with_redaction() {
        use aws_sdk_lambda::types::EnvironmentResponse;

        let mut vars = std::collections::HashMap::new();
        vars.insert("DB_HOST".to_owned(), "db.example.com".to_owned());
        vars.insert("DB_PASSWORD".to_owned(), "supersecret".to_owned());
        vars.insert("API_TOKEN".to_owned(), "tok-abc123".to_owned());
        vars.insert("APP_ENV".to_owned(), "production".to_owned());
        vars.insert("ENCRYPTION_KEY".to_owned(), "mykey".to_owned());
        vars.insert("MY_SECRET_VAR".to_owned(), "hidden".to_owned());

        let env_response = EnvironmentResponse::builder()
            .set_variables(Some(vars))
            .build();

        let f = aws_sdk_lambda::types::FunctionConfiguration::builder()
            .function_name("worker")
            .function_arn("arn:aws:lambda:us-east-1:111111111111:function:worker")
            .environment(env_response)
            .build();

        let (r, _) = map_function(&f, "111111111111", "us-east-1");
        let env = r.properties["env"]
            .as_object()
            .expect("env should be object");

        // Non-sensitive var: plain value preserved
        assert_eq!(env["DB_HOST"], "db.example.com");
        assert_eq!(env["APP_ENV"], "production");

        // Sensitive vars: values replaced with <redacted>
        assert_eq!(
            env["DB_PASSWORD"], "<redacted>",
            "PASSWORD should be redacted"
        );
        assert_eq!(env["API_TOKEN"], "<redacted>", "TOKEN should be redacted");
        assert_eq!(
            env["ENCRYPTION_KEY"], "<redacted>",
            "KEY should be redacted"
        );
        assert_eq!(
            env["MY_SECRET_VAR"], "<redacted>",
            "SECRET should be redacted"
        );
    }

    #[test]
    fn should_redact_env_name_is_case_insensitive() {
        assert!(should_redact_env_name("db_password"));
        assert!(should_redact_env_name("API_SECRET"));
        assert!(should_redact_env_name("auth_token"));
        assert!(should_redact_env_name("kms_key_id"));
        assert!(!should_redact_env_name("DB_HOST"));
        assert!(!should_redact_env_name("REGION"));
    }
}
