pub mod blast_radius;
pub mod propagation;
pub mod sim_graph;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::graph::GraphError;

#[derive(Debug, thiserror::Error)]
pub enum SimError {
    #[error("graph error: {0}")]
    Graph(#[from] GraphError),
    #[error("invalid simulation input: {0}")]
    Input(String),
}

/// What failed. The simulation finds everything that depends on the seed set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SimulationInput {
    Node { native_id: String },
    AvailabilityZone { az: String },
    Region { region: String },
    Account { account_id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Down,
    Degraded,
    AtRisk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpactedResource {
    pub native_id: String,
    pub canonical_type: crate::model::CanonicalType,
    pub account_id: String,
    pub region: String,
    pub severity: Severity,
    /// Distance (in propagation hops) from the nearest seed; seeds are 0.
    pub distance: u32,
    /// `true` if this resource is part of the seed set (the failure itself).
    pub is_seed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationResult {
    pub simulation: String, // e.g. "blast_radius"
    pub input: SimulationInput,
    pub seed_count: usize,
    pub impacted: Vec<ImpactedResource>,
    pub counts: SeverityCounts,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SeverityCounts {
    pub down: usize,
    pub degraded: usize,
    pub at_risk: usize,
}

/// A read-only analysis over a graph snapshot. v1 has one: BlastRadius.
#[async_trait]
pub trait Simulation: Send + Sync {
    fn name(&self) -> &'static str;
    async fn run(&self, input: &SimulationInput) -> Result<SimulationResult, SimError>;
}
