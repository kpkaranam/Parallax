use crate::model::EdgeType;

/// Direction failure travels relative to the stored edge direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Propagation {
    /// failure of `from` impacts `to` (e.g. CONTAINS: parent fails -> child fails)
    Along,
    /// failure of `to` impacts `from` (e.g. READS_FROM: source fails -> consumer impacted)
    Against,
    /// failure does not propagate across this edge
    None,
}

pub fn propagation_for(edge_type: EdgeType) -> Propagation {
    match edge_type {
        // Containment: parent fails → children fail.
        EdgeType::Contains => Propagation::Along,
        // Soft structural edges: sg/WAF (from) fails → covered resource (to) is at_risk.
        EdgeType::Allows | EdgeType::Protects => Propagation::Along,
        // Dependency edges: the depended-upon resource (to) fails → dependent (from) impacted.
        EdgeType::ReadsFrom
        | EdgeType::WritesTo
        | EdgeType::RoutesTo
        | EdgeType::Assumes
        | EdgeType::EncryptsWith => Propagation::Against,
        EdgeType::Monitors => Propagation::None,
    }
}

/// Soft edges weaken posture but don't take the dependent down: reaching a node
/// ONLY through soft edges classifies it `at_risk`.
pub fn is_soft(edge_type: EdgeType) -> bool {
    matches!(edge_type, EdgeType::Allows | EdgeType::Protects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EdgeType;

    #[test]
    fn contains_propagates_along() {
        assert_eq!(propagation_for(EdgeType::Contains), Propagation::Along);
    }

    #[test]
    fn action_edges_propagate_against() {
        for et in [
            EdgeType::ReadsFrom,
            EdgeType::WritesTo,
            EdgeType::RoutesTo,
            EdgeType::Assumes,
            EdgeType::EncryptsWith,
        ] {
            assert_eq!(propagation_for(et), Propagation::Against, "{et:?}");
        }
    }

    #[test]
    fn soft_structural_edges_propagate_along() {
        // ALLOWS and PROTECTS: the security group / WAF (from) covers the resource (to).
        // If the coverage fails, the resource loses posture → propagates Along.
        for et in [EdgeType::Allows, EdgeType::Protects] {
            assert_eq!(propagation_for(et), Propagation::Along, "{et:?}");
        }
    }

    #[test]
    fn monitors_does_not_propagate() {
        assert_eq!(propagation_for(EdgeType::Monitors), Propagation::None);
    }

    #[test]
    fn soft_edges_are_at_risk() {
        assert!(is_soft(EdgeType::Allows));
        assert!(is_soft(EdgeType::Protects));
        assert!(!is_soft(EdgeType::ReadsFrom));
        assert!(!is_soft(EdgeType::Contains));
    }
}
