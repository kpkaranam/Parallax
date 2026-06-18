use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use async_trait::async_trait;

use crate::graph::GraphStore;
use crate::model::{CanonicalResource, EdgeType, SeverityHint};
use crate::simulation::propagation::{is_soft, propagation_for, Propagation};
use crate::simulation::sim_graph::SimGraph;
use crate::simulation::{
    ImpactedResource, Severity, SeverityCounts, SimError, Simulation, SimulationInput,
    SimulationResult,
};

pub struct BlastRadius {
    store: Arc<dyn GraphStore>,
}

impl BlastRadius {
    pub fn new(store: Arc<dyn GraphStore>) -> Self {
        Self { store }
    }

    /// The neighbor a failure reaches across `edge` given which endpoint failed.
    /// Returns the impacted node id, or None if failure doesn't cross this edge.
    fn reached<'a>(edge: &'a crate::model::Edge, failed: &str) -> Option<&'a str> {
        match propagation_for(edge.edge_type) {
            Propagation::Along if edge.from_native_id == failed => Some(&edge.to_native_id),
            Propagation::Against if edge.to_native_id == failed => Some(&edge.from_native_id),
            _ => None,
        }
    }
}

/// Inputs the classifier needs per node.
struct NodeImpact<'a> {
    node: &'a CanonicalResource,
    is_seed: bool,
    /// Edge types that carried failure into this node (empty for seeds).
    reached_via: &'a [EdgeType],
}

fn classify(
    ni: &NodeImpact,
    sg: &SimGraph,
    failed: &HashSet<String>,
    input: &SimulationInput,
) -> Severity {
    if ni.is_seed {
        return Severity::Down;
    }
    // 1) soft-only: reached exclusively via ALLOWS/PROTECTS -> at_risk
    if !ni.reached_via.is_empty() && ni.reached_via.iter().all(|et| is_soft(*et)) {
        return Severity::AtRisk;
    }
    // 2) load balancer / router redundancy: if this node is a router whose
    //    failure came via ROUTES_TO, and it still has >=1 ROUTES_TO target NOT
    //    in the failed set -> degraded.
    if ni.reached_via.contains(&EdgeType::RoutesTo) {
        let surviving = sg
            .out_edges(&ni.node.native_id)
            .filter(|e| e.edge_type == EdgeType::RoutesTo && !failed.contains(&e.to_native_id))
            .count();
        if surviving > 0 {
            return Severity::Degraded;
        }
    }
    // 3) zone-resilience under an AZ outage (registry-driven, see CanonicalType::severity_hint).
    if matches!(input, SimulationInput::AvailabilityZone { .. }) {
        match ni.node.canonical_type.severity_hint() {
            SeverityHint::InherentlyRegional => return Severity::Degraded,
            SeverityHint::ZoneRedundantWhen(prop) => {
                if ni
                    .node
                    .properties
                    .get(prop)
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    return Severity::Degraded;
                }
            }
            SeverityHint::Zonal => {}
        }
    }
    Severity::Down
}

#[async_trait]
impl Simulation for BlastRadius {
    fn name(&self) -> &'static str {
        "blast_radius"
    }

    async fn run(&self, input: &SimulationInput) -> Result<SimulationResult, SimError> {
        let snap = self.store.get_graph().await?;
        let sg = SimGraph::from_snapshot(&snap);
        let seeds = sg.seed(input);
        let seed_set: HashSet<String> = seeds.iter().cloned().collect();

        // BFS over the propagation graph. distance[id] = hops from nearest seed.
        let mut distance: HashMap<String, u32> = HashMap::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        for s in &seeds {
            distance.insert(s.clone(), 0);
            queue.push_back(s.clone());
        }
        while let Some(cur) = queue.pop_front() {
            let d = distance[&cur];
            // failure at `cur` reaches neighbors across out- and in-edges
            let neighbors: Vec<String> = sg
                .out_edges(&cur)
                .chain(sg.in_edges(&cur))
                .filter_map(|e| Self::reached(e, &cur))
                .map(|s| s.to_string())
                .collect();
            for n in neighbors {
                if !distance.contains_key(&n) {
                    distance.insert(n.clone(), d + 1);
                    queue.push_back(n);
                }
            }
        }

        // Post-BFS: full failed set is now known.
        let failed: HashSet<String> = distance.keys().cloned().collect();

        // For each impacted non-seed node, collect all edge types that carried
        // failure into it from another node in `failed`. Done after BFS so that
        // a node first discovered via a soft edge but also reachable via a hard
        // edge ends up Down (all carrying edges are recorded).
        let mut reached_via: HashMap<String, Vec<EdgeType>> = HashMap::new();
        for id in &failed {
            if seed_set.contains(id) {
                continue;
            }
            let mut via = Vec::new();
            for e in sg.in_edges(id).chain(sg.out_edges(id)) {
                let other = if &e.from_native_id == id {
                    &e.to_native_id
                } else {
                    &e.from_native_id
                };
                if failed.contains(other) && Self::reached(e, other) == Some(id.as_str()) {
                    via.push(e.edge_type);
                }
            }
            reached_via.insert(id.clone(), via);
        }

        let mut impacted: Vec<ImpactedResource> = distance
            .keys()
            .filter_map(|id| sg.node(id).map(|n| (id, n)))
            .map(|(id, n)| {
                let is_seed = seed_set.contains(id);
                let via = reached_via.get(id).map(|v| v.as_slice()).unwrap_or(&[]);
                let ni = NodeImpact {
                    node: n,
                    is_seed,
                    reached_via: via,
                };
                ImpactedResource {
                    native_id: id.clone(),
                    canonical_type: n.canonical_type,
                    account_id: n.account_id.clone(),
                    region: n.region.clone(),
                    severity: classify(&ni, &sg, &failed, input),
                    distance: distance[id],
                    is_seed,
                }
            })
            .collect();
        impacted.sort_by(|a, b| {
            a.distance
                .cmp(&b.distance)
                .then(a.native_id.cmp(&b.native_id))
        });

        let counts = SeverityCounts {
            down: impacted
                .iter()
                .filter(|i| i.severity == Severity::Down)
                .count(),
            degraded: impacted
                .iter()
                .filter(|i| i.severity == Severity::Degraded)
                .count(),
            at_risk: impacted
                .iter()
                .filter(|i| i.severity == Severity::AtRisk)
                .count(),
        };

        Ok(SimulationResult {
            simulation: self.name().to_string(),
            input: input.clone(),
            seed_count: seeds.len(),
            impacted,
            counts,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        CanonicalResource, CanonicalType, Edge, EdgeType, GraphSnapshot, ResourceState,
    };
    use crate::simulation::SimulationInput;

    fn res(id: &str, ct: CanonicalType) -> CanonicalResource {
        CanonicalResource {
            canonical_type: ct,
            provider: "aws".into(),
            native_id: id.into(),
            account_id: "acct".into(),
            region: "us-east-1".into(),
            name: id.into(),
            properties: serde_json::json!({}),
            snapshot_id: "s".into(),
            state: ResourceState::Active,
            discovered_at: "t".into(),
        }
    }

    fn make_sg(nodes: Vec<CanonicalResource>, edges: Vec<Edge>) -> SimGraph {
        let snap = GraphSnapshot {
            nodes,
            edges,
            org_nodes: vec![],
            account_edges: vec![],
        };
        SimGraph::from_snapshot(&snap)
    }

    // --- classify unit tests ---

    #[test]
    fn classify_seed_is_always_down() {
        let node = res("a", CanonicalType::VirtualMachine);
        let sg = make_sg(vec![node.clone()], vec![]);
        let failed: HashSet<String> = ["a".to_string()].into();
        let ni = NodeImpact {
            node: &node,
            is_seed: true,
            reached_via: &[EdgeType::Allows], // soft — but seed overrides
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "a".into()
                }
            ),
            Severity::Down
        );
    }

    #[test]
    fn classify_soft_only_is_at_risk() {
        let node = res("inst", CanonicalType::VirtualMachine);
        let sg_node = res("sg", CanonicalType::VirtualNetwork);
        let edge = Edge {
            from_native_id: "sg".into(),
            to_native_id: "inst".into(),
            edge_type: EdgeType::Allows,
        };
        let sg = make_sg(vec![sg_node, node.clone()], vec![edge]);
        let failed: HashSet<String> = ["sg".to_string(), "inst".to_string()].into();
        let ni = NodeImpact {
            node: &node,
            is_seed: false,
            reached_via: &[EdgeType::Allows],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "sg".into()
                }
            ),
            Severity::AtRisk
        );
    }

    #[test]
    fn classify_soft_and_hard_is_down() {
        // Node reached via both Allows (soft) and ReadsFrom (hard) -> Down
        let node = res("inst", CanonicalType::VirtualMachine);
        let sg = make_sg(vec![node.clone()], vec![]);
        let failed: HashSet<String> = ["inst".to_string()].into();
        let ni = NodeImpact {
            node: &node,
            is_seed: false,
            reached_via: &[EdgeType::Allows, EdgeType::ReadsFrom],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "x".into()
                }
            ),
            Severity::Down
        );
    }

    #[test]
    fn classify_routes_to_with_surviving_target_is_degraded() {
        let lb = res("lb", CanonicalType::LoadBalancer);
        let t1 = res("t1", CanonicalType::VirtualMachine);
        let t2 = res("t2", CanonicalType::VirtualMachine);
        let edges = vec![
            Edge {
                from_native_id: "lb".into(),
                to_native_id: "t1".into(),
                edge_type: EdgeType::RoutesTo,
            },
            Edge {
                from_native_id: "lb".into(),
                to_native_id: "t2".into(),
                edge_type: EdgeType::RoutesTo,
            },
        ];
        let sg = make_sg(vec![lb.clone(), t1, t2], edges);
        // t1 failed, t2 survived
        let failed: HashSet<String> = ["lb".to_string(), "t1".to_string()].into();
        let ni = NodeImpact {
            node: &lb,
            is_seed: false,
            reached_via: &[EdgeType::RoutesTo],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "t1".into()
                }
            ),
            Severity::Degraded
        );
    }

    #[test]
    fn classify_routes_to_all_targets_down_is_down() {
        let lb = res("lb", CanonicalType::LoadBalancer);
        let t1 = res("t1", CanonicalType::VirtualMachine);
        let edges = vec![Edge {
            from_native_id: "lb".into(),
            to_native_id: "t1".into(),
            edge_type: EdgeType::RoutesTo,
        }];
        let sg = make_sg(vec![lb.clone(), t1], edges);
        // both lb and t1 are in failed
        let failed: HashSet<String> = ["lb".to_string(), "t1".to_string()].into();
        let ni = NodeImpact {
            node: &lb,
            is_seed: false,
            reached_via: &[EdgeType::RoutesTo],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "t1".into()
                }
            ),
            Severity::Down
        );
    }

    #[test]
    fn classify_multi_az_db_in_az_outage_is_degraded() {
        let mut db = res("db", CanonicalType::RelationalDb);
        db.properties = serde_json::json!({"multi_az": true});
        let sg = make_sg(vec![db.clone()], vec![]);
        let failed: HashSet<String> = ["db".to_string()].into();
        let ni = NodeImpact {
            node: &db,
            is_seed: false,
            reached_via: &[EdgeType::Contains],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::AvailabilityZone {
                    az: "us-east-1a".into()
                }
            ),
            Severity::Degraded
        );
    }

    #[test]
    fn classify_multi_az_db_in_node_outage_is_down() {
        // multi_az does NOT grant Degraded if the db is directly seeded (node outage)
        let mut db = res("db", CanonicalType::RelationalDb);
        db.properties = serde_json::json!({"multi_az": true});
        let sg = make_sg(vec![db.clone()], vec![]);
        let failed: HashSet<String> = ["db".to_string()].into();
        let ni = NodeImpact {
            node: &db,
            is_seed: false,
            reached_via: &[EdgeType::Contains],
        };
        // Node-scoped input: multi_az rule doesn't fire
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::Node {
                    native_id: "subnet".into()
                }
            ),
            Severity::Down
        );
    }

    #[test]
    fn classify_multi_az_warehouse_in_az_outage_is_degraded() {
        // DataWarehouse is now ZoneRedundantWhen("multi_az") — a multi_az warehouse
        // degrades (not down) under an AZ outage, like a multi_az database.
        let mut wh = res("wh", CanonicalType::DataWarehouse);
        wh.properties = serde_json::json!({"multi_az": true});
        let sg = make_sg(vec![wh.clone()], vec![]);
        let failed: HashSet<String> = ["wh".to_string()].into();
        let ni = NodeImpact {
            node: &wh,
            is_seed: false,
            reached_via: &[EdgeType::Contains],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::AvailabilityZone {
                    az: "us-east-1a".into()
                }
            ),
            Severity::Degraded
        );
    }

    #[test]
    fn classify_regional_type_in_az_outage_is_degraded() {
        // An inherently-regional service (e.g. object storage) survives the loss
        // of a single AZ -> Degraded rather than Down.
        let bucket = res("b", CanonicalType::ObjectStorage);
        let sg = make_sg(vec![bucket.clone()], vec![]);
        let failed: HashSet<String> = ["b".to_string()].into();
        let ni = NodeImpact {
            node: &bucket,
            is_seed: false,
            reached_via: &[EdgeType::Contains],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::AvailabilityZone {
                    az: "us-east-1a".into()
                }
            ),
            Severity::Degraded
        );
    }

    #[test]
    fn classify_zonal_type_in_az_outage_is_down() {
        // A zonal resource reached by an AZ outage is Down.
        let vm = res("vm", CanonicalType::VirtualMachine);
        let sg = make_sg(vec![vm.clone()], vec![]);
        let failed: HashSet<String> = ["vm".to_string()].into();
        let ni = NodeImpact {
            node: &vm,
            is_seed: false,
            reached_via: &[EdgeType::Contains],
        };
        assert_eq!(
            classify(
                &ni,
                &sg,
                &failed,
                &SimulationInput::AvailabilityZone {
                    az: "us-east-1a".into()
                }
            ),
            Severity::Down
        );
    }
}
