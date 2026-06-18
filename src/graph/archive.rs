use std::collections::{BTreeMap, HashMap, HashSet};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::graph::GraphError;
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};

/// Snapshot retention applied on write. OSS default keeps a generous window;
/// set `PARALLAX_MAX_SNAPSHOTS` (0 = unlimited) to change.
pub fn max_snapshots() -> usize {
    std::env::var("PARALLAX_MAX_SNAPSHOTS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .map(|n| if n == 0 { usize::MAX } else { n })
        .unwrap_or(30)
}

/// Stable content id over a resource's *semantic* fields. Excludes `native_id`
/// (the identity key, carried by the manifest), `snapshot_id`/`discovered_at`
/// (per-run metadata), and `state` (lifecycle).
pub fn version_id(r: &CanonicalResource) -> String {
    let canon = serde_json::json!({
        "canonical_type": r.canonical_type,
        "provider": r.provider,
        "account_id": r.account_id,
        "region": r.region,
        "name": r.name,
        "properties": sorted(&r.properties),
    });
    let s = serde_json::to_string(&canon).expect("serialize canonical resource");
    let mut h = Sha256::new();
    h.update(s.as_bytes());
    format!("{:x}", h.finalize())
}

/// Recursively sort object keys so logically-equal JSON hashes identically
/// (defensive even though serde_json's Map is BTreeMap-backed by default).
fn sorted(v: &serde_json::Value) -> serde_json::Value {
    match v {
        serde_json::Value::Object(m) => {
            let bt: BTreeMap<String, serde_json::Value> =
                m.iter().map(|(k, val)| (k.clone(), sorted(val))).collect();
            serde_json::Value::Object(bt.into_iter().collect())
        }
        serde_json::Value::Array(a) => serde_json::Value::Array(a.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

/// A deduplicated resource version (content only; `native_id` lives in the manifest).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ResourceVersion {
    pub version_id: String,
    pub canonical_type: CanonicalType,
    pub provider: String,
    pub account_id: String,
    pub region: String,
    pub name: String,
    pub properties: serde_json::Value,
}

impl ResourceVersion {
    pub fn from_resource(r: &CanonicalResource) -> Self {
        Self {
            version_id: version_id(r),
            canonical_type: r.canonical_type,
            provider: r.provider.clone(),
            account_id: r.account_id.clone(),
            region: r.region.clone(),
            name: r.name.clone(),
            properties: r.properties.clone(),
        }
    }
    /// Rehydrate a CanonicalResource for a given native_id + snapshot metadata.
    pub fn to_resource(
        &self,
        native_id: &str,
        snapshot_id: &str,
        discovered_at: &str,
    ) -> CanonicalResource {
        CanonicalResource {
            canonical_type: self.canonical_type,
            provider: self.provider.clone(),
            native_id: native_id.to_string(),
            account_id: self.account_id.clone(),
            region: self.region.clone(),
            name: self.name.clone(),
            properties: self.properties.clone(),
            snapshot_id: snapshot_id.to_string(),
            state: crate::model::ResourceState::Active,
            discovered_at: discovered_at.to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Provenance {
    pub covered_account_ids: Vec<String>,
    pub skipped_account_ids: Vec<String>,
}

/// What the discovery engine hands to the archive.
#[derive(Debug, Clone)]
pub struct ArchivedSnapshot {
    pub snapshot_id: String,
    pub discovered_at: String,
    pub provenance: Provenance,
    pub resources: Vec<CanonicalResource>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotSummaryRow {
    pub snapshot_id: String,
    pub discovered_at: String,
    pub resources: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotContents {
    pub snapshot_id: String,
    pub discovered_at: String,
    pub provenance: Provenance,
    pub resources: Vec<CanonicalResource>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotRef {
    pub snapshot_id: String,
    pub discovered_at: String,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChangedResource {
    pub native_id: String,
    pub from: CanonicalResource,
    pub to: CanonicalResource,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct EdgeDiff {
    pub added: Vec<Edge>,
    pub removed: Vec<Edge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SnapshotDiff {
    pub from: SnapshotRef,
    pub to: SnapshotRef,
    pub added: Vec<CanonicalResource>,
    pub removed: Vec<CanonicalResource>,
    pub changed: Vec<ChangedResource>,
    pub edges: EdgeDiff,
}

fn snapshot_ref(c: &SnapshotContents) -> SnapshotRef {
    SnapshotRef {
        snapshot_id: c.snapshot_id.clone(),
        discovered_at: c.discovered_at.clone(),
        provenance: c.provenance.clone(),
    }
}

/// Pure diff of two resolved snapshots, compared by `native_id`. Deterministic
/// (results sorted by native_id; edges by their tuple).
pub fn diff_contents(from: &SnapshotContents, to: &SnapshotContents) -> SnapshotDiff {
    let from_by: HashMap<&str, &CanonicalResource> = from
        .resources
        .iter()
        .map(|r| (r.native_id.as_str(), r))
        .collect();
    let to_by: HashMap<&str, &CanonicalResource> = to
        .resources
        .iter()
        .map(|r| (r.native_id.as_str(), r))
        .collect();

    let mut added = Vec::new();
    let mut changed = Vec::new();
    for r in &to.resources {
        match from_by.get(r.native_id.as_str()) {
            None => added.push(r.clone()),
            Some(prev) => {
                if version_id(prev) != version_id(r) {
                    changed.push(ChangedResource {
                        native_id: r.native_id.clone(),
                        from: (*prev).clone(),
                        to: r.clone(),
                    });
                }
            }
        }
    }
    let mut removed: Vec<CanonicalResource> = from
        .resources
        .iter()
        .filter(|r| !to_by.contains_key(r.native_id.as_str()))
        .cloned()
        .collect();

    added.sort_by(|a, b| a.native_id.cmp(&b.native_id));
    removed.sort_by(|a, b| a.native_id.cmp(&b.native_id));
    changed.sort_by(|a, b| a.native_id.cmp(&b.native_id));

    let key = |e: &Edge| {
        (
            e.from_native_id.clone(),
            e.to_native_id.clone(),
            e.edge_type,
        )
    };
    let from_keys: HashSet<(String, String, EdgeType)> = from.edges.iter().map(key).collect();
    let to_keys: HashSet<(String, String, EdgeType)> = to.edges.iter().map(key).collect();
    let mut e_added: Vec<Edge> = to
        .edges
        .iter()
        .filter(|e| !from_keys.contains(&key(e)))
        .cloned()
        .collect();
    let mut e_removed: Vec<Edge> = from
        .edges
        .iter()
        .filter(|e| !to_keys.contains(&key(e)))
        .cloned()
        .collect();
    e_added.sort_by_key(|a| key(a));
    e_removed.sort_by_key(|a| key(a));

    SnapshotDiff {
        from: snapshot_ref(from),
        to: snapshot_ref(to),
        added,
        removed,
        changed,
        edges: EdgeDiff {
            added: e_added,
            removed: e_removed,
        },
    }
}

/// Historical-snapshot archive. Separate from `GraphStore`; both concrete stores
/// implement it. The live graph is untouched.
#[async_trait]
pub trait SnapshotArchive: Send + Sync {
    /// Persist a snapshot: dedup its versions, store the manifest, then prune to
    /// `max_snapshots` (deleting oldest manifests + orphaned versions). Returns
    /// the number of old snapshots pruned.
    async fn write_snapshot(
        &self,
        snapshot: ArchivedSnapshot,
        max_snapshots: usize,
    ) -> Result<usize, GraphError>;
    /// Retained snapshots, newest first.
    async fn list_snapshots(&self) -> Result<Vec<SnapshotSummaryRow>, GraphError>;
    /// Full resources+edges of one snapshot; `None` if not retained.
    async fn get_snapshot_resources(
        &self,
        snapshot_id: &str,
    ) -> Result<Option<SnapshotContents>, GraphError>;
    /// Diff two retained snapshots; `None` if either id is unknown.
    async fn diff(&self, from: &str, to: &str) -> Result<Option<SnapshotDiff>, GraphError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType, ResourceState};

    fn res(native_id: &str, name: &str, props: serde_json::Value) -> CanonicalResource {
        CanonicalResource {
            canonical_type: CanonicalType::RelationalDb,
            provider: "aws".into(),
            native_id: native_id.into(),
            account_id: "a1".into(),
            region: "us-east-1".into(),
            name: name.into(),
            properties: props,
            snapshot_id: "ignored".into(),
            state: ResourceState::Active,
            discovered_at: "ignored".into(),
        }
    }
    fn contents(id: &str, resources: Vec<CanonicalResource>, edges: Vec<Edge>) -> SnapshotContents {
        SnapshotContents {
            snapshot_id: id.into(),
            discovered_at: format!("{id}-t"),
            provenance: Provenance {
                covered_account_ids: vec!["a1".into()],
                skipped_account_ids: vec![],
            },
            resources,
            edges,
        }
    }

    #[test]
    fn version_id_is_stable_and_ignores_run_metadata_and_lifecycle() {
        let mut a = res("db", "orders", serde_json::json!({"engine": "postgres"}));
        let mut b = a.clone();
        // change only the excluded fields
        b.snapshot_id = "different".into();
        b.discovered_at = "different".into();
        b.state = ResourceState::Stale;
        assert_eq!(version_id(&a), version_id(&b));
        // change a semantic field -> different version
        a.name = "orders-v2".into();
        assert_ne!(version_id(&a), version_id(&b));
    }

    #[test]
    fn version_id_is_insensitive_to_property_key_order() {
        let a = res(
            "db",
            "orders",
            serde_json::json!({"engine": "postgres", "multi_az": true}),
        );
        let b = res(
            "db",
            "orders",
            serde_json::json!({"multi_az": true, "engine": "postgres"}),
        );
        assert_eq!(version_id(&a), version_id(&b));
    }

    #[test]
    fn diff_classifies_added_removed_changed_and_unchanged() {
        let from = contents(
            "s1",
            vec![
                res("keep", "keep", serde_json::json!({"v": 1})),
                res("gone", "gone", serde_json::json!({})),
                res("change", "change", serde_json::json!({"v": 1})),
            ],
            vec![],
        );
        let to = contents(
            "s2",
            vec![
                res("keep", "keep", serde_json::json!({"v": 1})), // unchanged
                res("new", "new", serde_json::json!({})),         // added
                res("change", "change", serde_json::json!({"v": 2})), // changed
            ],
            vec![],
        );
        let d = diff_contents(&from, &to);
        assert_eq!(
            d.added
                .iter()
                .map(|r| r.native_id.as_str())
                .collect::<Vec<_>>(),
            ["new"]
        );
        assert_eq!(
            d.removed
                .iter()
                .map(|r| r.native_id.as_str())
                .collect::<Vec<_>>(),
            ["gone"]
        );
        assert_eq!(d.changed.len(), 1);
        assert_eq!(d.changed[0].native_id, "change");
        assert_eq!(d.changed[0].from.properties, serde_json::json!({"v": 1}));
        assert_eq!(d.changed[0].to.properties, serde_json::json!({"v": 2}));
        assert_eq!(d.from.snapshot_id, "s1");
        assert_eq!(d.to.snapshot_id, "s2");
    }

    #[test]
    fn diff_computes_edge_added_and_removed() {
        let e = |f: &str, t: &str| Edge {
            from_native_id: f.into(),
            to_native_id: t.into(),
            edge_type: EdgeType::ReadsFrom,
        };
        let from = contents("s1", vec![], vec![e("a", "b"), e("a", "c")]);
        let to = contents("s2", vec![], vec![e("a", "c"), e("a", "d")]);
        let d = diff_contents(&from, &to);
        assert_eq!(d.edges.added, vec![e("a", "d")]);
        assert_eq!(d.edges.removed, vec![e("a", "b")]);
    }
}
