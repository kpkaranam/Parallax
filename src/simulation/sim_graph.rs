use std::collections::{BTreeMap, HashMap};

use crate::model::{CanonicalResource, Edge, GraphSnapshot, ResourceState};
use crate::simulation::SimulationInput;

/// An in-memory view of the ACTIVE graph for traversal: stale nodes and any
/// edge touching a stale/unknown node are excluded.
pub struct SimGraph {
    nodes: BTreeMap<String, CanonicalResource>,
    edges: Vec<Edge>,
    /// adjacency by endpoint for O(1) neighbor lookup during BFS
    out_by_from: HashMap<String, Vec<usize>>,
    in_by_to: HashMap<String, Vec<usize>>,
}

impl SimGraph {
    pub fn from_snapshot(snap: &GraphSnapshot) -> Self {
        let nodes: BTreeMap<String, CanonicalResource> = snap
            .nodes
            .iter()
            .filter(|n| n.state == ResourceState::Active)
            .map(|n| (n.native_id.clone(), n.clone()))
            .collect();
        let mut edges = Vec::new();
        let mut out_by_from: HashMap<String, Vec<usize>> = HashMap::new();
        let mut in_by_to: HashMap<String, Vec<usize>> = HashMap::new();
        for e in &snap.edges {
            if nodes.contains_key(&e.from_native_id) && nodes.contains_key(&e.to_native_id) {
                let idx = edges.len();
                out_by_from
                    .entry(e.from_native_id.clone())
                    .or_default()
                    .push(idx);
                in_by_to
                    .entry(e.to_native_id.clone())
                    .or_default()
                    .push(idx);
                edges.push(e.clone());
            }
        }
        Self {
            nodes,
            edges,
            out_by_from,
            in_by_to,
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.nodes.contains_key(id)
    }
    pub fn node(&self, id: &str) -> Option<&CanonicalResource> {
        self.nodes.get(id)
    }
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }
    /// Edges leaving `id` (id is the `from`).
    pub fn out_edges(&self, id: &str) -> impl Iterator<Item = &Edge> {
        self.out_by_from
            .get(id)
            .into_iter()
            .flatten()
            .map(move |&i| &self.edges[i])
    }
    /// Edges entering `id` (id is the `to`).
    pub fn in_edges(&self, id: &str) -> impl Iterator<Item = &Edge> {
        self.in_by_to
            .get(id)
            .into_iter()
            .flatten()
            .map(move |&i| &self.edges[i])
    }

    /// Resolve the seed set (the directly-failed resources) for an input.
    pub fn seed(&self, input: &SimulationInput) -> Vec<String> {
        match input {
            SimulationInput::Node { native_id } => {
                if self.nodes.contains_key(native_id) {
                    vec![native_id.clone()]
                } else {
                    Vec::new()
                }
            }
            SimulationInput::Account { account_id } => self
                .nodes
                .values()
                .filter(|n| &n.account_id == account_id)
                .map(|n| n.native_id.clone())
                .collect(),
            SimulationInput::Region { region } => self
                .nodes
                .values()
                .filter(|n| &n.region == region)
                .map(|n| n.native_id.clone())
                .collect(),
            SimulationInput::AvailabilityZone { az } => self
                .nodes
                .values()
                .filter(|n| {
                    n.properties
                        .get("availability_zone")
                        .and_then(|v| v.as_str())
                        == Some(az.as_str())
                })
                .map(|n| n.native_id.clone())
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    fn res(
        id: &str,
        ct: CanonicalType,
        account: &str,
        region: &str,
        state: ResourceState,
    ) -> CanonicalResource {
        CanonicalResource {
            canonical_type: ct,
            provider: "aws".into(),
            native_id: id.into(),
            account_id: account.into(),
            region: region.into(),
            name: id.into(),
            properties: serde_json::json!({}),
            snapshot_id: "s".into(),
            state,
            discovered_at: "t".into(),
        }
    }

    fn snapshot(nodes: Vec<CanonicalResource>, edges: Vec<Edge>) -> GraphSnapshot {
        GraphSnapshot {
            nodes,
            edges,
            org_nodes: vec![],
            account_edges: vec![],
        }
    }

    #[test]
    fn sim_graph_excludes_stale_nodes_and_their_edges() {
        let g = snapshot(
            vec![
                res(
                    "a",
                    CanonicalType::ServerlessFunction,
                    "acct",
                    "us-east-1",
                    ResourceState::Active,
                ),
                res(
                    "b",
                    CanonicalType::RelationalDb,
                    "acct",
                    "us-east-1",
                    ResourceState::Stale,
                ),
            ],
            vec![Edge {
                from_native_id: "a".into(),
                to_native_id: "b".into(),
                edge_type: EdgeType::ReadsFrom,
            }],
        );
        let sg = SimGraph::from_snapshot(&g);
        assert!(sg.contains("a"));
        assert!(!sg.contains("b"));
        // edge to a stale node is dropped
        assert!(sg.edges().is_empty());
    }

    #[test]
    fn seed_by_node_account_region() {
        let g = snapshot(
            vec![
                res(
                    "a",
                    CanonicalType::VirtualMachine,
                    "acct-1",
                    "us-east-1",
                    ResourceState::Active,
                ),
                res(
                    "b",
                    CanonicalType::VirtualMachine,
                    "acct-1",
                    "us-west-2",
                    ResourceState::Active,
                ),
                res(
                    "c",
                    CanonicalType::VirtualMachine,
                    "acct-2",
                    "us-east-1",
                    ResourceState::Active,
                ),
            ],
            vec![],
        );
        let sg = SimGraph::from_snapshot(&g);
        assert_eq!(
            sg.seed(&SimulationInput::Node {
                native_id: "a".into()
            }),
            vec!["a".to_string()]
        );
        let mut acct = sg.seed(&SimulationInput::Account {
            account_id: "acct-1".into(),
        });
        acct.sort();
        assert_eq!(acct, vec!["a".to_string(), "b".to_string()]);
        let mut region = sg.seed(&SimulationInput::Region {
            region: "us-east-1".into(),
        });
        region.sort();
        assert_eq!(region, vec!["a".to_string(), "c".to_string()]);
    }

    #[test]
    fn seed_by_az_uses_availability_zone_property() {
        let mut subnet = res(
            "subnet-1",
            CanonicalType::VirtualNetwork,
            "acct",
            "us-east-1",
            ResourceState::Active,
        );
        subnet.properties =
            serde_json::json!({"subtype": "subnet", "availability_zone": "us-east-1a"});
        let g = snapshot(vec![subnet], vec![]);
        let sg = SimGraph::from_snapshot(&g);
        assert_eq!(
            sg.seed(&SimulationInput::AvailabilityZone {
                az: "us-east-1a".into()
            }),
            vec!["subnet-1".to_string()]
        );
    }

    #[test]
    fn unknown_node_seed_is_empty() {
        let sg = SimGraph::from_snapshot(&snapshot(vec![], vec![]));
        assert!(sg
            .seed(&SimulationInput::Node {
                native_id: "ghost".into()
            })
            .is_empty());
    }
}
