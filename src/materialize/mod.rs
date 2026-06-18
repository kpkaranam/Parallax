pub mod floci;
pub mod plan;
pub mod provisioners;
pub mod sample;
pub mod sandbox;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::model::{CanonicalResource, CanonicalType};

#[derive(Debug, thiserror::Error)]
pub enum EmulatorError {
    #[error("emulator not reachable at {endpoint}: {reason}")]
    Unreachable { endpoint: String, reason: String },
    #[error("provisioning error: {0}")]
    Provision(String),
}

/// How well an emulator can host a canonical type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// Provisions cleanly as an equivalent resource.
    Full,
    /// Provisions, but with cosmetic differences from production.
    Approximate,
    /// Cannot be hosted; will be stubbed.
    Unsupported,
}

/// An AWS-compatible emulator Parallax can provision onto. Integration is at
/// the AWS-API boundary only; implementations carry no emulator-specific SDK.
#[async_trait]
pub trait EmulatorProvider: Send + Sync {
    /// The AWS endpoint URL (e.g. http://localhost:4566).
    fn endpoint(&self) -> &str;
    /// The region used for provisioning.
    fn region(&self) -> &str;
    /// Capability for a canonical type.
    fn supports(&self, canonical_type: CanonicalType) -> Support;
    /// Block until the emulator answers, or error. v1: a cheap reachability probe.
    async fn ensure_running(&self) -> Result<(), EmulatorError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Mapped,
    Approximated,
    Stubbed,
}

impl Disposition {
    pub fn from_support(s: Support) -> Self {
        match s {
            Support::Full => Disposition::Mapped,
            Support::Approximate => Disposition::Approximated,
            Support::Unsupported => Disposition::Stubbed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedResource {
    pub resource: CanonicalResource,
    pub disposition: Disposition,
    /// Human-readable note (e.g. why stubbed, or what is approximated).
    pub reason: String,
    /// Original native_ids that must be provisioned before this one (CONTAINS parents).
    pub depends_on: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterializationPlan {
    /// Resources in provisioning order (parents before children).
    pub resources: Vec<PlannedResource>,
}

impl MaterializationPlan {
    pub fn counts(&self) -> DispositionCounts {
        let mut c = DispositionCounts::default();
        for p in &self.resources {
            match p.disposition {
                Disposition::Mapped => c.mapped += 1,
                Disposition::Approximated => c.approximated += 1,
                Disposition::Stubbed => c.stubbed += 1,
            }
        }
        c
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct DispositionCounts {
    pub mapped: usize,
    pub approximated: usize,
    pub stubbed: usize,
}

/// Outcome of actually provisioning one resource against the emulator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceOutcome {
    pub native_id: String,
    pub canonical_type: CanonicalType,
    pub disposition: Disposition,
    /// "created" | "stubbed" | "failed"
    pub status: String,
    /// new emulator id when created (bucket name / new vpc id / queue url / arn)
    pub emulator_id: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaterializationReport {
    pub dry_run: bool,
    pub endpoint: String,
    pub counts: DispositionCounts,
    pub outcomes: Vec<ResourceOutcome>,
}

/// Provisions a `MaterializationPlan` against an emulator, maintaining an
/// original-id → new-emulator-id remap table so children reference freshly-
/// created parents.
pub struct Materializer;

impl Default for Materializer {
    fn default() -> Self {
        Self::new()
    }
}

impl Materializer {
    pub fn new() -> Self {
        Self
    }

    /// Provision a plan against the emulator. `dry_run` records "planned"
    /// outcomes without any create_* call. Per-resource failures are recorded
    /// and do not abort the run. Maintains original-id -> new-emulator-id so
    /// children (subnets, SGs) reference freshly-created parents.
    pub async fn apply(
        &self,
        plan: &MaterializationPlan,
        edges: &[crate::model::Edge],
        provider: &dyn EmulatorProvider,
        dry_run: bool,
    ) -> Result<MaterializationReport, EmulatorError> {
        use std::collections::HashMap;

        use crate::discovery::AwsClients;

        // CONTAINS parent of each child (original ids).
        let parent_of: HashMap<&str, &str> = edges
            .iter()
            .filter(|e| e.edge_type == crate::model::EdgeType::Contains)
            .map(|e| (e.to_native_id.as_str(), e.from_native_id.as_str()))
            .collect();

        let clients = if dry_run {
            None
        } else {
            provider.ensure_running().await?;
            Some(AwsClients::for_emulator(provider.endpoint(), provider.region()).await)
        };

        let mut id_map: HashMap<String, String> = HashMap::new();
        let mut outcomes = Vec::new();
        for p in &plan.resources {
            let nid = p.resource.native_id.clone();
            if dry_run {
                outcomes.push(ResourceOutcome {
                    native_id: nid,
                    canonical_type: p.resource.canonical_type,
                    disposition: p.disposition,
                    status: "planned".into(),
                    emulator_id: None,
                    detail: Some(p.reason.clone()),
                });
                continue;
            }
            if p.disposition == Disposition::Stubbed {
                outcomes.push(ResourceOutcome {
                    native_id: nid,
                    canonical_type: p.resource.canonical_type,
                    disposition: p.disposition,
                    status: "stubbed".into(),
                    emulator_id: None,
                    detail: Some(p.reason.clone()),
                });
                continue;
            }
            let clients = clients.as_ref().unwrap();
            let parent_new = parent_of
                .get(p.resource.native_id.as_str())
                .and_then(|orig_parent| id_map.get(*orig_parent))
                .map(|s| s.as_str());
            match provisioners::provision(&p.resource, parent_new, clients).await {
                Ok(new_id) => {
                    id_map.insert(p.resource.native_id.clone(), new_id.clone());
                    outcomes.push(ResourceOutcome {
                        native_id: nid,
                        canonical_type: p.resource.canonical_type,
                        disposition: p.disposition,
                        status: "created".into(),
                        emulator_id: Some(new_id),
                        detail: Some(p.reason.clone()),
                    });
                }
                Err(e) => outcomes.push(ResourceOutcome {
                    native_id: nid,
                    canonical_type: p.resource.canonical_type,
                    disposition: p.disposition,
                    status: "failed".into(),
                    emulator_id: None,
                    detail: Some(e.to_string()),
                }),
            }
        }

        // counts come from the plan (dispositions), not outcomes.
        Ok(MaterializationReport {
            dry_run,
            endpoint: provider.endpoint().to_string(),
            counts: plan.counts(),
            outcomes,
        })
    }
}
