pub mod archive;
pub mod memory;
pub mod neo4j;

use async_trait::async_trait;

use crate::model::{CanonicalResource, Edge, GraphSnapshot, OrgNode};

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error("graph backend error: {0}")]
    Backend(String),
}

#[async_trait]
pub trait GraphStore: Send + Sync {
    /// Insert or fully overwrite resources, keyed by `native_id` (last write wins).
    async fn upsert_resources(&self, resources: &[CanonicalResource]) -> Result<(), GraphError>;
    /// Insert edges, deduplicated by (from, to, type), stamping each with
    /// `snapshot_id` (the run in which it was last observed). Edges referencing
    /// unknown `:Resource` endpoints are silently dropped.
    async fn upsert_edges(&self, edges: &[Edge], snapshot_id: &str) -> Result<(), GraphError>;
    /// Remove resource→resource edges whose `snapshot_id` differs from the given
    /// one, except edges where EITHER endpoint belongs to an account in
    /// `skip_account_ids` (that account's collectors failed; its edges are not
    /// proven absent). Returns the number of edges removed. Account/org edges
    /// are not affected.
    async fn sweep_stale_edges(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError>;
    async fn get_graph(&self) -> Result<GraphSnapshot, GraphError>;
    /// Mark every ACTIVE resource whose `snapshot_id` differs from `snapshot_id`
    /// as stale — including resources of accounts that have left the discovery
    /// scope — EXCEPT resources whose `account_id` is in `skip_account_ids`
    /// (accounts whose collectors failed this run: their absence from the new
    /// snapshot proves nothing). Returns the number transitioned to stale.
    async fn mark_stale_except(
        &self,
        snapshot_id: &str,
        skip_account_ids: &[String],
    ) -> Result<usize, GraphError>;
    /// Upsert org hierarchy nodes (Organization / OrgUnit / CloudAccount),
    /// keyed on `native_id`. These are NOT `:Resource` nodes and are therefore
    /// exempt from stale-marking. Parent→child `CONTAINS` edges are created
    /// between org nodes when `parent_native_id` is present.
    ///
    /// NOTE: org ↔ resource containment edges (CloudAccount→Resource) are NOT
    /// stored here; use `upsert_account_edges` for those.
    async fn upsert_org_tree(&self, nodes: &[OrgNode]) -> Result<(), GraphError>;
    /// Upsert CONTAINS edges from `CloudAccount` org nodes to `:Resource` nodes.
    /// The "from" side is matched by `native_id` among org nodes (not `:Resource`),
    /// so this method has separate matching logic from `upsert_edges`.
    /// Edges whose endpoints don't exist are silently dropped.
    async fn upsert_account_edges(&self, edges: &[Edge]) -> Result<(), GraphError>;
}
