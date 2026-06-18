use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::graph::GraphStore;
use crate::materialize::plan::build_plan;
use crate::materialize::sample::sample_topology;
use crate::materialize::{EmulatorError, EmulatorProvider, MaterializationReport, Materializer};
use crate::model::ResourceState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxReport {
    pub materialization: MaterializationReport,
    pub stub_nodes_inserted: usize,
    pub discovered: bool,
}

/// Seed the bundled sample topology onto the emulator, optionally discover the
/// created resources into the graph, and insert stub nodes for sample elements
/// the emulator could not host — so the graph shows the whole topology.
pub async fn seed_sandbox(
    store: Arc<dyn GraphStore>,
    provider: &dyn EmulatorProvider,
    discover: bool,
) -> Result<SandboxReport, EmulatorError> {
    let (resources, edges) = sample_topology();
    let plan = build_plan(&resources, &edges, provider);
    let materialization = Materializer::new()
        .apply(&plan, &edges, provider, false)
        .await?;

    // Optionally discover what was actually created on the emulator.
    if discover {
        run_emulator_discovery(store.clone(), provider).await?;
    }

    // Insert stub nodes for every Stubbed sample element (so the graph is whole).
    let stub_resources: Vec<_> = plan
        .resources
        .iter()
        .filter(|p| p.disposition == crate::materialize::Disposition::Stubbed)
        .map(|p| {
            let mut r = p.resource.clone();
            r.provider = "floci".into();
            r.state = ResourceState::Active;
            r.snapshot_id = "sandbox".into();
            // mark as a stub so the UI can badge it
            if let serde_json::Value::Object(map) = &mut r.properties {
                map.insert("stub".into(), serde_json::Value::Bool(true));
            } else {
                r.properties = serde_json::json!({"stub": true});
            }
            r
        })
        .collect();
    store
        .upsert_resources(&stub_resources)
        .await
        .map_err(|e| EmulatorError::Provision(e.to_string()))?;
    let stub_nodes_inserted = stub_resources.len();

    Ok(SandboxReport {
        materialization,
        stub_nodes_inserted,
        discovered: discover,
    })
}

async fn run_emulator_discovery(
    store: Arc<dyn GraphStore>,
    provider: &dyn EmulatorProvider,
) -> Result<(), EmulatorError> {
    use crate::discovery::collectors::default_collectors;
    use crate::discovery::providers::aws::AwsProvider;
    use crate::discovery::{DiscoveryEngine, DiscoveryScope};
    use crate::scope::{AccountTarget, CredentialStrategy};

    let scope = DiscoveryScope {
        accounts: vec![AccountTarget {
            account_id: "000000000000".into(),
            name: "sandbox".into(),
            org_path: "/root".into(),
            credential_strategy: CredentialStrategy::Ambient,
        }],
        region: provider.region().to_string(),
        endpoint_url: Some(provider.endpoint().to_string()),
        org_nodes: vec![],
    };
    DiscoveryEngine::new(store)
        .run(&scope, &AwsProvider::new(default_collectors()))
        .await
        .map(|_| ())
        .map_err(|e| EmulatorError::Provision(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materialize::{EmulatorProvider, Support};
    use crate::model::CanonicalType;

    // A provider that "supports" nothing and is always reachable: lets us test
    // the stub-fill path (every sample element becomes a graph stub) without an
    // emulator.
    struct NullProvider;

    #[async_trait::async_trait]
    impl EmulatorProvider for NullProvider {
        fn endpoint(&self) -> &str {
            "http://stub"
        }
        fn region(&self) -> &str {
            "us-east-1"
        }
        fn supports(&self, _ct: CanonicalType) -> Support {
            Support::Unsupported
        }
        async fn ensure_running(&self) -> Result<(), crate::materialize::EmulatorError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn seeding_with_unsupported_provider_stubs_all_into_graph() {
        let store = std::sync::Arc::new(crate::graph::memory::InMemoryGraphStore::default());
        let report = seed_sandbox(store.clone(), &NullProvider, /*discover=*/ false)
            .await
            .unwrap();
        // all sample resources stubbed
        assert!(report.materialization.counts.stubbed > 0);
        assert_eq!(report.materialization.counts.mapped, 0);
        // stub nodes inserted into the graph
        let g = store.get_graph().await.unwrap();
        assert!(!g.nodes.is_empty());
        assert!(g.nodes.iter().all(|n| n
            .properties
            .get("stub")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)));
    }
}
