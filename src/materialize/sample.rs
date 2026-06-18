use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType, ResourceState};

/// A 3-tier sample topology for sandbox seeding and plan testing.
///
/// Includes supported types (S3, SQS, SNS, DynamoDB, RDS, VPC networking) and
/// stubbed types (Lambda, CloudFront) to exercise the full disposition matrix.
pub fn sample_topology() -> (Vec<CanonicalResource>, Vec<Edge>) {
    let account = "000000000000";
    let provider = "aws";
    let region = "us-east-1";
    let snap = "sample";
    let ts = "2026-06-14T00:00:00Z";

    macro_rules! res {
        ($ct:expr, $id:expr, $name:expr, $props:tt) => {
            CanonicalResource {
                canonical_type: $ct,
                provider: provider.into(),
                native_id: $id.into(),
                account_id: account.into(),
                region: region.into(),
                name: $name.into(),
                properties: serde_json::json!($props),
                snapshot_id: snap.into(),
                state: ResourceState::Active,
                discovered_at: ts.into(),
            }
        };
    }

    let resources = vec![
        // VirtualNetwork: VPC (parent of subnet, SG, RDS)
        res!(
            CanonicalType::VirtualNetwork,
            "sandbox-vpc",
            "parallax-sandbox-vpc",
            { "subtype": "vpc", "cidr_block": "10.0.0.0/16" }
        ),
        // VirtualNetwork: Subnet inside VPC
        res!(
            CanonicalType::VirtualNetwork,
            "sandbox-subnet",
            "parallax-sandbox-subnet",
            { "subtype": "subnet", "cidr_block": "10.0.1.0/24" }
        ),
        // VirtualNetwork: Security Group inside VPC
        res!(
            CanonicalType::VirtualNetwork,
            "sandbox-sg",
            "parallax-sandbox-sg",
            { "subtype": "security_group" }
        ),
        // RelationalDb: RDS Postgres inside VPC
        res!(
            CanonicalType::RelationalDb,
            "sandbox-rds",
            "parallax-sandbox-rds",
            { "engine": "postgres" }
        ),
        // ObjectStorage: S3 bucket
        res!(
            CanonicalType::ObjectStorage,
            "arn:aws:s3:::parallax-sandbox-assets",
            "parallax-sandbox-assets",
            {}
        ),
        // MessageQueue: SQS queue
        res!(
            CanonicalType::MessageQueue,
            "sandbox-queue",
            "parallax-sandbox-queue",
            { "kind": "queue" }
        ),
        // MessageQueue: SNS topic
        res!(
            CanonicalType::MessageQueue,
            "sandbox-topic",
            "parallax-sandbox-topic",
            { "kind": "topic" }
        ),
        // NoSqlDb: DynamoDB table
        res!(
            CanonicalType::NoSqlDb,
            "sandbox-ddb",
            "parallax-sandbox-ddb",
            {}
        ),
        // ServerlessFunction: Lambda — STUBBED (FlociProvider.supports = Unsupported)
        res!(
            CanonicalType::ServerlessFunction,
            "sandbox-fn",
            "parallax-sandbox-fn",
            {}
        ),
        // Cdn: CloudFront — STUBBED
        res!(CanonicalType::Cdn, "sandbox-cdn", "parallax-sandbox-cdn", {
        }),
    ];

    let edges = vec![
        // VPC contains subnet
        Edge {
            from_native_id: "sandbox-vpc".into(),
            to_native_id: "sandbox-subnet".into(),
            edge_type: EdgeType::Contains,
        },
        // VPC contains security group
        Edge {
            from_native_id: "sandbox-vpc".into(),
            to_native_id: "sandbox-sg".into(),
            edge_type: EdgeType::Contains,
        },
        // VPC contains RDS
        Edge {
            from_native_id: "sandbox-vpc".into(),
            to_native_id: "sandbox-rds".into(),
            edge_type: EdgeType::Contains,
        },
        // Lambda reads from RDS
        Edge {
            from_native_id: "sandbox-fn".into(),
            to_native_id: "sandbox-rds".into(),
            edge_type: EdgeType::ReadsFrom,
        },
        // Lambda writes to SQS queue
        Edge {
            from_native_id: "sandbox-fn".into(),
            to_native_id: "sandbox-queue".into(),
            edge_type: EdgeType::WritesTo,
        },
        // CloudFront routes to S3 bucket
        Edge {
            from_native_id: "sandbox-cdn".into(),
            to_native_id: "arn:aws:s3:::parallax-sandbox-assets".into(),
            edge_type: EdgeType::RoutesTo,
        },
    ];

    (resources, edges)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CanonicalType;

    #[test]
    fn sample_topology_is_well_formed() {
        let (resources, edges) = sample_topology();
        // every edge endpoint exists among the resources
        let ids: std::collections::HashSet<&str> =
            resources.iter().map(|r| r.native_id.as_str()).collect();
        for e in &edges {
            assert!(
                ids.contains(e.from_native_id.as_str()),
                "missing {}",
                e.from_native_id
            );
            assert!(
                ids.contains(e.to_native_id.as_str()),
                "missing {}",
                e.to_native_id
            );
        }
        // includes at least one supported and one stubbed-type resource
        assert!(resources
            .iter()
            .any(|r| r.canonical_type == CanonicalType::ObjectStorage));
        assert!(resources
            .iter()
            .any(|r| r.canonical_type == CanonicalType::ServerlessFunction));
        // a VPC parents a subnet
        assert!(edges
            .iter()
            .any(|e| e.edge_type == crate::model::EdgeType::Contains));
    }
}
