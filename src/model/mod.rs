use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalType {
    ContainerCluster,
    VirtualMachine,
    ServerlessFunction,
    RelationalDb,
    NoSqlDb,
    Cache,
    MessageQueue,
    ObjectStorage,
    LoadBalancer,
    VirtualNetwork,
    Cdn,
    Dns,
    Iam,
    SecretsManager,
    KeyManagement,
    Waf,
    Monitoring,
    ServiceMesh,
    DataWarehouse,
    MlPlatform,
}

impl CanonicalType {
    pub const ALL: [CanonicalType; 20] = [
        CanonicalType::ContainerCluster,
        CanonicalType::VirtualMachine,
        CanonicalType::ServerlessFunction,
        CanonicalType::RelationalDb,
        CanonicalType::NoSqlDb,
        CanonicalType::Cache,
        CanonicalType::MessageQueue,
        CanonicalType::ObjectStorage,
        CanonicalType::LoadBalancer,
        CanonicalType::VirtualNetwork,
        CanonicalType::Cdn,
        CanonicalType::Dns,
        CanonicalType::Iam,
        CanonicalType::SecretsManager,
        CanonicalType::KeyManagement,
        CanonicalType::Waf,
        CanonicalType::Monitoring,
        CanonicalType::ServiceMesh,
        CanonicalType::DataWarehouse,
        CanonicalType::MlPlatform,
    ];

    pub fn meta(&self) -> CanonicalTypeMeta {
        use CanonicalCategory::*;
        match self {
            CanonicalType::ContainerCluster => CanonicalTypeMeta {
                id: "container_cluster",
                display_name: "Container Cluster",
                category: Compute,
                neo4j_label: "ContainerCluster",
                description: "A managed Kubernetes/container orchestration cluster.",
            },
            CanonicalType::VirtualMachine => CanonicalTypeMeta {
                id: "virtual_machine",
                display_name: "Virtual Machine",
                category: Compute,
                neo4j_label: "VirtualMachine",
                description: "A virtual compute instance.",
            },
            CanonicalType::ServerlessFunction => CanonicalTypeMeta {
                id: "serverless_function",
                display_name: "Serverless Function",
                category: Compute,
                neo4j_label: "ServerlessFunction",
                description: "An event-driven serverless function or app.",
            },
            CanonicalType::RelationalDb => CanonicalTypeMeta {
                id: "relational_db",
                display_name: "Relational Database",
                category: Data,
                neo4j_label: "RelationalDB",
                description: "A managed SQL relational database.",
            },
            CanonicalType::NoSqlDb => CanonicalTypeMeta {
                id: "no_sql_db",
                display_name: "NoSQL Database",
                category: Data,
                neo4j_label: "NoSQLDB",
                description: "A managed NoSQL / key-value / document database.",
            },
            CanonicalType::Cache => CanonicalTypeMeta {
                id: "cache",
                display_name: "Cache",
                category: Data,
                neo4j_label: "Cache",
                description: "An in-memory cache cluster.",
            },
            CanonicalType::MessageQueue => CanonicalTypeMeta {
                id: "message_queue",
                display_name: "Message Queue",
                category: Data,
                neo4j_label: "MessageQueue",
                description: "A message queue, topic, or event stream.",
            },
            CanonicalType::ObjectStorage => CanonicalTypeMeta {
                id: "object_storage",
                display_name: "Object Storage",
                category: Data,
                neo4j_label: "ObjectStorage",
                description: "A bucket-based object store.",
            },
            CanonicalType::LoadBalancer => CanonicalTypeMeta {
                id: "load_balancer",
                display_name: "Load Balancer",
                category: Network,
                neo4j_label: "LoadBalancer",
                description: "A network or application load balancer.",
            },
            CanonicalType::VirtualNetwork => CanonicalTypeMeta {
                id: "virtual_network",
                display_name: "Virtual Network",
                category: Network,
                neo4j_label: "VirtualNetwork",
                description: "A virtual network, subnet, or security boundary.",
            },
            CanonicalType::Cdn => CanonicalTypeMeta {
                id: "cdn",
                display_name: "CDN",
                category: Network,
                neo4j_label: "CDN",
                description: "A content delivery network distribution.",
            },
            CanonicalType::Dns => CanonicalTypeMeta {
                id: "dns",
                display_name: "DNS",
                category: Network,
                neo4j_label: "DNSZone",
                description: "A DNS zone or record set.",
            },
            CanonicalType::Iam => CanonicalTypeMeta {
                id: "iam",
                display_name: "IAM",
                category: Security,
                neo4j_label: "IAMRole",
                description: "An identity, role, or access principal.",
            },
            CanonicalType::SecretsManager => CanonicalTypeMeta {
                id: "secrets_manager",
                display_name: "Secrets Manager",
                category: Security,
                neo4j_label: "Secret",
                description: "A managed secret store.",
            },
            CanonicalType::KeyManagement => CanonicalTypeMeta {
                id: "key_management",
                display_name: "Key Management",
                category: Security,
                neo4j_label: "KMSKey",
                description: "An encryption key management service.",
            },
            CanonicalType::Waf => CanonicalTypeMeta {
                id: "waf",
                display_name: "Web Application Firewall",
                category: Security,
                neo4j_label: "WAF",
                description: "A web application firewall policy.",
            },
            CanonicalType::Monitoring => CanonicalTypeMeta {
                id: "monitoring",
                display_name: "Monitoring",
                category: Observability,
                neo4j_label: "Monitor",
                description: "A monitoring alarm, alert, or log group.",
            },
            CanonicalType::ServiceMesh => CanonicalTypeMeta {
                id: "service_mesh",
                display_name: "Service Mesh",
                category: Network,
                neo4j_label: "ServiceMesh",
                description: "A service mesh for service-to-service traffic.",
            },
            CanonicalType::DataWarehouse => CanonicalTypeMeta {
                id: "data_warehouse",
                display_name: "Data Warehouse",
                category: Data,
                neo4j_label: "DataWarehouse",
                description: "An analytical data warehouse.",
            },
            CanonicalType::MlPlatform => CanonicalTypeMeta {
                id: "ml_platform",
                display_name: "ML Platform",
                category: Compute,
                neo4j_label: "MLEndpoint",
                description: "A machine-learning platform, endpoint, or workspace.",
            },
        }
    }

    /// Label baked into Cypher query strings (labels cannot be parameterized).
    /// Safe because values come only from this enum.
    pub fn neo4j_label(&self) -> &'static str {
        self.meta().neo4j_label
    }

    /// How an availability-zone outage affects this type (see [`SeverityHint`]).
    /// Internal to simulation — NOT exposed in the `/api/canonical-types` DTO.
    pub fn severity_hint(&self) -> SeverityHint {
        use SeverityHint::*;
        match self {
            CanonicalType::RelationalDb | CanonicalType::DataWarehouse | CanonicalType::Cache => {
                ZoneRedundantWhen("multi_az")
            }
            CanonicalType::NoSqlDb
            | CanonicalType::ObjectStorage
            | CanonicalType::Dns
            | CanonicalType::Cdn
            | CanonicalType::Iam
            | CanonicalType::SecretsManager
            | CanonicalType::KeyManagement
            | CanonicalType::MessageQueue
            | CanonicalType::ServerlessFunction
            | CanonicalType::Monitoring
            | CanonicalType::Waf => InherentlyRegional,
            CanonicalType::ContainerCluster
            | CanonicalType::VirtualMachine
            | CanonicalType::LoadBalancer
            | CanonicalType::VirtualNetwork
            | CanonicalType::ServiceMesh
            | CanonicalType::MlPlatform => Zonal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalCategory {
    Network,
    Compute,
    Data,
    Security,
    Observability,
}

#[derive(Debug, Clone, Copy)]
pub struct CanonicalTypeMeta {
    pub id: &'static str,
    pub display_name: &'static str,
    pub category: CanonicalCategory,
    pub neo4j_label: &'static str,
    pub description: &'static str,
}

/// Per-canonical-type hint for how an availability-zone outage affects this type.
/// Internal to simulation — NOT exposed in the `/api/canonical-types` DTO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeverityHint {
    /// Zonal: an AZ outage that reaches this type takes it Down (default).
    Zonal,
    /// Survives an AZ outage when the named boolean property is set (→ Degraded).
    ZoneRedundantWhen(&'static str),
    /// Regional/global service: an AZ outage degrades rather than downs it.
    InherentlyRegional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceState {
    Active,
    Stale,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CanonicalResource {
    pub canonical_type: CanonicalType,
    pub provider: String,
    pub native_id: String,
    pub account_id: String,
    pub region: String,
    pub name: String,
    pub properties: serde_json::Value,
    pub snapshot_id: String,
    pub state: ResourceState,
    pub discovered_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EdgeType {
    Contains,
    RoutesTo,
    ReadsFrom,
    WritesTo,
    Allows,
    Assumes,
    EncryptsWith,
    Monitors,
    Protects,
}

impl EdgeType {
    pub const ALL: [EdgeType; 9] = [
        EdgeType::Contains,
        EdgeType::RoutesTo,
        EdgeType::ReadsFrom,
        EdgeType::WritesTo,
        EdgeType::Allows,
        EdgeType::Assumes,
        EdgeType::EncryptsWith,
        EdgeType::Monitors,
        EdgeType::Protects,
    ];

    /// Relationship type baked into Cypher (cannot be parameterized).
    pub fn cypher_name(&self) -> &'static str {
        match self {
            EdgeType::Contains => "CONTAINS",
            EdgeType::RoutesTo => "ROUTES_TO",
            EdgeType::ReadsFrom => "READS_FROM",
            EdgeType::WritesTo => "WRITES_TO",
            EdgeType::Allows => "ALLOWS",
            EdgeType::Assumes => "ASSUMES",
            EdgeType::EncryptsWith => "ENCRYPTS_WITH",
            EdgeType::Monitors => "MONITORS",
            EdgeType::Protects => "PROTECTS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Edge {
    pub from_native_id: String,
    pub to_native_id: String,
    pub edge_type: EdgeType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrgNodeKind {
    Organization,
    OrgUnit,
    CloudAccount,
}

impl OrgNodeKind {
    pub fn neo4j_label(&self) -> &'static str {
        match self {
            OrgNodeKind::Organization => "Organization",
            OrgNodeKind::OrgUnit => "OrgUnit",
            OrgNodeKind::CloudAccount => "CloudAccount",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrgNode {
    pub kind: OrgNodeKind,
    pub native_id: String, // org id / ou id / account id
    pub name: String,
    pub parent_native_id: Option<String>, // None for the Organization root
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct GraphSnapshot {
    pub nodes: Vec<CanonicalResource>,
    pub edges: Vec<Edge>,
    /// Org hierarchy nodes (Organization / OrgUnit / CloudAccount).
    /// Not `:Resource` nodes — the org hierarchy itself is reconstructed
    /// from `parent_native_id`, so org→org edges are NOT in `edges`.
    #[serde(default)]
    pub org_nodes: Vec<OrgNode>,
    /// CloudAccount→Resource CONTAINS edges (account owns top-level resource).
    /// Kept separate from `edges`, which is Resource→Resource only.
    #[serde(default)]
    pub account_edges: Vec<Edge>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_type_serde_round_trip() {
        for ct in CanonicalType::ALL {
            let s = serde_json::to_string(&ct).unwrap();
            let back: CanonicalType = serde_json::from_str(&s).unwrap();
            assert_eq!(ct, back);
        }
    }

    #[test]
    fn there_are_twenty_canonical_types() {
        let unique: std::collections::HashSet<_> = CanonicalType::ALL.into_iter().collect();
        assert_eq!(unique.len(), 20);
    }

    #[test]
    fn neo4j_labels_are_unique_and_alphanumeric() {
        let mut seen = std::collections::HashSet::new();
        for ct in CanonicalType::ALL {
            let label = ct.neo4j_label();
            assert!(!label.is_empty());
            assert!(label.chars().all(|c| c.is_ascii_alphanumeric()), "{label}");
            assert!(seen.insert(label), "duplicate label {label}");
        }
    }

    #[test]
    fn edge_type_cypher_names_are_screaming_snake() {
        let mut seen = std::collections::HashSet::new();
        for et in EdgeType::ALL {
            let name = et.cypher_name();
            assert!(!name.is_empty());
            assert!(
                name.chars().all(|c| c.is_ascii_uppercase() || c == '_'),
                "{name}"
            );
            assert!(seen.insert(name), "duplicate relationship type {name}");
            // Serde form and Cypher relationship type are intentionally identical.
            assert_eq!(serde_json::to_string(&et).unwrap(), format!("\"{name}\""));
        }
    }

    #[test]
    fn org_node_kind_serde_round_trip() {
        let kinds = [
            OrgNodeKind::Organization,
            OrgNodeKind::OrgUnit,
            OrgNodeKind::CloudAccount,
        ];
        for k in kinds {
            let s = serde_json::to_string(&k).unwrap();
            let back: OrgNodeKind = serde_json::from_str(&s).unwrap();
            assert_eq!(k, back);
        }
    }

    #[test]
    fn org_node_neo4j_labels_are_unique_and_alphanumeric() {
        let kinds = [
            OrgNodeKind::Organization,
            OrgNodeKind::OrgUnit,
            OrgNodeKind::CloudAccount,
        ];
        let mut seen = std::collections::HashSet::new();
        for k in kinds {
            let label = k.neo4j_label();
            assert!(!label.is_empty());
            assert!(label.chars().all(|c| c.is_ascii_alphanumeric()), "{label}");
            assert!(seen.insert(label), "duplicate org label {label}");
        }
    }

    #[test]
    fn org_node_serde_round_trip() {
        let node = OrgNode {
            kind: OrgNodeKind::CloudAccount,
            native_id: "123456789012".into(),
            name: "prod".into(),
            parent_native_id: Some("o-abc123".into()),
        };
        let s = serde_json::to_string(&node).unwrap();
        let back: OrgNode = serde_json::from_str(&s).unwrap();
        assert_eq!(node, back);
    }

    #[test]
    fn org_node_root_has_no_parent() {
        let node = OrgNode {
            kind: OrgNodeKind::Organization,
            native_id: "o-root123".into(),
            name: "my-org".into(),
            parent_native_id: None,
        };
        let s = serde_json::to_string(&node).unwrap();
        let back: OrgNode = serde_json::from_str(&s).unwrap();
        assert_eq!(back.parent_native_id, None);
    }

    #[test]
    fn graph_snapshot_org_nodes_defaults_empty() {
        let json = r#"{"nodes":[],"edges":[]}"#;
        let snap: GraphSnapshot = serde_json::from_str(json).unwrap();
        assert!(snap.org_nodes.is_empty());
    }

    #[test]
    fn canonical_resource_serde_round_trip() {
        let r = CanonicalResource {
            canonical_type: CanonicalType::RelationalDb,
            provider: "aws".into(),
            native_id: "arn:aws:rds:us-east-1:123456789012:db:orders".into(),
            account_id: "123456789012".into(),
            region: "us-east-1".into(),
            name: "orders".into(),
            properties: serde_json::json!({"engine": "postgres", "multi_az": true}),
            snapshot_id: "snap-1".into(),
            state: ResourceState::Active,
            discovered_at: "2026-06-11T00:00:00Z".into(),
        };
        let s = serde_json::to_string(&r).unwrap();
        let back: CanonicalResource = serde_json::from_str(&s).unwrap();
        assert_eq!(r, back);
    }
}

#[cfg(test)]
mod meta_tests {
    use super::*;

    #[test]
    fn meta_id_matches_serde_and_is_complete() {
        for ct in CanonicalType::ALL {
            let m = ct.meta();
            let serde_id = serde_json::to_value(ct)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string();
            assert_eq!(serde_id, m.id, "serde id must equal meta().id for {ct:?}");
            assert_eq!(ct.neo4j_label(), m.neo4j_label);
            assert!(!m.display_name.is_empty(), "display_name empty for {ct:?}");
            assert!(!m.description.is_empty(), "description empty for {ct:?}");
        }
    }

    #[test]
    fn severity_hints_are_assigned() {
        use SeverityHint::*;
        assert_eq!(
            CanonicalType::RelationalDb.severity_hint(),
            ZoneRedundantWhen("multi_az")
        );
        assert_eq!(
            CanonicalType::ObjectStorage.severity_hint(),
            InherentlyRegional
        );
        assert_eq!(CanonicalType::NoSqlDb.severity_hint(), InherentlyRegional);
        assert_eq!(CanonicalType::VirtualMachine.severity_hint(), Zonal);
        assert_eq!(
            CanonicalType::DataWarehouse.severity_hint(),
            ZoneRedundantWhen("multi_az")
        );
        assert_eq!(
            CanonicalType::Cache.severity_hint(),
            ZoneRedundantWhen("multi_az")
        );
        // every type resolves (exhaustive match — no catch-all)
        for ct in CanonicalType::ALL {
            let _ = ct.severity_hint();
        }
    }
}
