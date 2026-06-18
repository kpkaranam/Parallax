use std::sync::Arc;

use parallax::config::Config;
use parallax::graph::neo4j::Neo4jGraphStore;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cfg = Config::from_env();
    let store = Neo4jGraphStore::connect(&cfg.neo4j_uri, &cfg.neo4j_user, &cfg.neo4j_password)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, uri = %cfg.neo4j_uri,
                "failed to connect to Neo4j — is it running? (docker compose up neo4j)");
            std::process::exit(1);
        });

    let aws_config = aws_config::defaults(aws_config::BehaviorVersion::latest())
        .load()
        .await;
    let resolver = Arc::new(parallax::scope::aws::AwsScopeResolver::new(
        aws_config,
        std::env::var("PARALLAX_DISCOVERY_ROLE")
            .unwrap_or_else(|_| parallax::scope::aws::DEFAULT_DISCOVERY_ROLE.into()),
    ));

    let store = Arc::new(store);

    let mut providers: parallax::api::ProviderRegistry = std::collections::HashMap::new();
    providers.insert(
        "aws".to_string(),
        parallax::api::ProviderEntry {
            provider: std::sync::Arc::new(
                parallax::discovery::providers::aws::AwsProvider::default_aws(),
            ),
            scope_resolver: Some(resolver),
        },
    );

    if let Some(scope) = cfg.gcp_scope.clone() {
        match parallax::discovery::providers::gcp::client::GcpClient::from_adc().await {
            Ok(client) => {
                let api: std::sync::Arc<dyn parallax::discovery::providers::gcp::client::GcpApi> =
                    std::sync::Arc::new(client);
                providers.insert(
                    "gcp".to_string(),
                    parallax::api::ProviderEntry {
                        provider: std::sync::Arc::new(
                            parallax::discovery::providers::gcp::GcpProvider::new(api.clone()),
                        ),
                        scope_resolver: Some(std::sync::Arc::new(
                            parallax::scope::gcp::GcpScopeResolver::new(api, scope),
                        )),
                    },
                );
                tracing::info!("gcp provider enabled");
            }
            Err(e) => tracing::warn!(
                error = %e,
                "gcp scope set but ADC credentials unavailable; gcp provider disabled"
            ),
        }
    }

    if let Some(scope) = cfg.azure_scope.clone() {
        match parallax::discovery::providers::azure::client::AzureClient::from_default().await {
            Ok(client) => {
                let api: std::sync::Arc<
                    dyn parallax::discovery::providers::azure::client::AzureApi,
                > = std::sync::Arc::new(client);
                providers.insert(
                    "azure".to_string(),
                    parallax::api::ProviderEntry {
                        provider: std::sync::Arc::new(
                            parallax::discovery::providers::azure::AzureProvider::new(api.clone()),
                        ),
                        scope_resolver: Some(std::sync::Arc::new(
                            parallax::scope::azure::AzureScopeResolver::new(api, scope),
                        )),
                    },
                );
                tracing::info!("azure provider enabled");
            }
            Err(e) => tracing::warn!(
                error = %e,
                "azure scope set but DefaultAzureCredential unavailable; azure provider disabled"
            ),
        }
    }

    if let Some(scope) = cfg.oci_scope.clone() {
        let client = if cfg.oci_auth.as_deref() == Some("instance_principal") {
            parallax::discovery::providers::oci::client::OciClient::from_instance_principal().await
        } else {
            parallax::discovery::providers::oci::client::OciClient::from_config()
        };
        match client {
            Ok(client) => {
                let region = client.region().to_string();
                let api: std::sync::Arc<dyn parallax::discovery::providers::oci::client::OciApi> =
                    std::sync::Arc::new(client);
                providers.insert(
                    "oci".to_string(),
                    parallax::api::ProviderEntry {
                        provider: std::sync::Arc::new(
                            parallax::discovery::providers::oci::OciProvider::new(
                                api.clone(),
                                region,
                            ),
                        ),
                        scope_resolver: Some(std::sync::Arc::new(
                            parallax::scope::oci::OciScopeResolver::new(api, scope),
                        )),
                    },
                );
                tracing::info!("oci provider enabled");
            }
            Err(e) => tracing::warn!(
                error = %e,
                "oci scope set but auth unavailable (config key or instance principal); oci provider disabled"
            ),
        }
    }

    let router = parallax::api::app_with_options(parallax::api::ApiOptions {
        store: store.clone(),
        backend_timeout: std::time::Duration::from_secs(10),
        providers,
        floci_endpoint: cfg.floci_endpoint.clone(),
        archive: Some(store.clone()),
    });

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, addr = %cfg.bind_addr,
                "failed to bind listener — check BIND_ADDR");
            std::process::exit(1);
        });
    tracing::info!("parallax-api listening on {}", cfg.bind_addr);
    axum::serve(listener, router).await.unwrap();
}
