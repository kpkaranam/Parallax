use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::materialize::{
    Disposition, EmulatorProvider, MaterializationPlan, PlannedResource, Support,
};
use crate::model::{CanonicalResource, Edge, EdgeType};

/// Classify each resource by the provider's capability and order them so every
/// CONTAINS parent precedes its children. Cycle-safe (Kahn's algorithm with a
/// deterministic fallback that appends any remaining nodes).
pub fn build_plan(
    resources: &[CanonicalResource],
    edges: &[Edge],
    provider: &dyn EmulatorProvider,
) -> MaterializationPlan {
    let ids: BTreeSet<&str> = resources.iter().map(|r| r.native_id.as_str()).collect();

    // CONTAINS dependency edges restricted to resources present in this set.
    let mut deps: BTreeMap<&str, Vec<&str>> = resources
        .iter()
        .map(|r| (r.native_id.as_str(), Vec::new()))
        .collect();
    let mut indegree: BTreeMap<&str, usize> = resources
        .iter()
        .map(|r| (r.native_id.as_str(), 0))
        .collect();
    for e in edges.iter().filter(|e| e.edge_type == EdgeType::Contains) {
        let (p, c) = (e.from_native_id.as_str(), e.to_native_id.as_str());
        if ids.contains(p) && ids.contains(c) {
            deps.entry(c).or_default().push(p); // child depends on parent
            *indegree.get_mut(c).unwrap() += 1;
        }
    }

    // Kahn's algorithm over parent->child; deterministic (BTree order).
    let mut queue: VecDeque<&str> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(k, _)| *k)
        .collect();
    let mut order: Vec<&str> = Vec::new();
    let mut indeg = indegree.clone();
    while let Some(n) = queue.pop_front() {
        order.push(n);
        for e in edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Contains && e.from_native_id == n)
        {
            let c = e.to_native_id.as_str();
            if let Some(d) = indeg.get_mut(c) {
                *d -= 1;
                if *d == 0 {
                    queue.push_back(c);
                }
            }
        }
    }
    // Cycle fallback: append any nodes not yet ordered (deterministic).
    for r in resources {
        if !order.contains(&r.native_id.as_str()) {
            order.push(r.native_id.as_str());
        }
    }

    let by_id: BTreeMap<&str, &CanonicalResource> = resources
        .iter()
        .map(|r| (r.native_id.as_str(), r))
        .collect();
    let planned = order
        .into_iter()
        .map(|id| {
            let r = by_id[id];
            let support = provider.supports(r.canonical_type);
            let disposition = Disposition::from_support(support);
            let reason = match support {
                Support::Full => "provisions cleanly".to_string(),
                Support::Approximate => {
                    "provisioned with cosmetic differences from production".to_string()
                }
                Support::Unsupported => format!(
                    "{:?} is not hostable on this emulator; stubbed",
                    r.canonical_type
                ),
            };
            PlannedResource {
                resource: r.clone(),
                disposition,
                reason,
                depends_on: deps
                    .get(id)
                    .map(|v| v.iter().map(|s| s.to_string()).collect())
                    .unwrap_or_default(),
            }
        })
        .collect();
    MaterializationPlan { resources: planned }
}
