use aws_sdk_ec2::error::ProvideErrorMetadata as _;
use aws_sdk_ec2::types::{SecurityGroup, Subnet, Vpc};

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct NetworkCollector;

pub fn map_vpc(vpc: &Vpc, account_id: &str, region: &str) -> CanonicalResource {
    let id = vpc.vpc_id().unwrap_or_default();
    resource(
        CanonicalType::VirtualNetwork,
        id,
        id,
        account_id,
        region,
        serde_json::json!({
            "subtype": "vpc",
            "cidr_block": vpc.cidr_block().unwrap_or_default(),
            "is_default": vpc.is_default().unwrap_or(false),
        }),
    )
}

pub fn map_subnet(
    subnet: &Subnet,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let id = subnet.subnet_id().unwrap_or_default();
    let r = resource(
        CanonicalType::VirtualNetwork,
        id,
        id,
        account_id,
        region,
        serde_json::json!({
            "subtype": "subnet",
            "cidr_block": subnet.cidr_block().unwrap_or_default(),
            "availability_zone": subnet.availability_zone().unwrap_or_default(),
        }),
    );
    let edge = subnet.vpc_id().map(|vpc| Edge {
        from_native_id: vpc.into(),
        to_native_id: id.into(),
        edge_type: EdgeType::Contains,
    });
    (r, edge)
}

pub fn map_security_group(
    sg: &SecurityGroup,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let id = sg.group_id().unwrap_or_default();
    let r = resource(
        CanonicalType::VirtualNetwork,
        id,
        sg.group_name().unwrap_or(id),
        account_id,
        region,
        serde_json::json!({
            "subtype": "security_group",
            "description": sg.description().unwrap_or_default(),
        }),
    );
    let edge = sg.vpc_id().map(|vpc| Edge {
        from_native_id: vpc.into(),
        to_native_id: id.into(),
        edge_type: EdgeType::Contains,
    });
    (r, edge)
}

#[async_trait::async_trait]
impl Collector for NetworkCollector {
    fn name(&self) -> &'static str {
        "network"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let ec2 = clients.ec2();
        let mut out = CollectorOutput::default();

        // Single-call form (M1-scale); EC2 describe calls support .into_paginator()
        // but for M1 scale the simple send() form is sufficient.
        let vpcs = ec2.describe_vpcs().send().await.map_err(|e| {
            classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
        })?;
        for vpc in vpcs.vpcs() {
            out.resources
                .push(map_vpc(vpc, &account.account_id, region));
        }

        let subnets = ec2.describe_subnets().send().await.map_err(|e| {
            classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
        })?;
        for s in subnets.subnets() {
            let (r, e) = map_subnet(s, &account.account_id, region);
            out.resources.push(r);
            out.edges.extend(e);
        }

        let sgs = ec2.describe_security_groups().send().await.map_err(|e| {
            classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
        })?;
        for sg in sgs.security_groups() {
            let (r, e) = map_security_group(sg, &account.account_id, region);
            out.resources.push(r);
            out.edges.extend(e);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, EdgeType};

    #[test]
    fn vpc_maps_to_virtual_network() {
        let vpc = aws_sdk_ec2::types::Vpc::builder()
            .vpc_id("vpc-123")
            .cidr_block("10.0.0.0/16")
            .build();
        let r = map_vpc(&vpc, "111111111111", "us-east-1");
        assert_eq!(r.canonical_type, CanonicalType::VirtualNetwork);
        assert_eq!(r.native_id, "vpc-123");
        assert_eq!(r.properties["subtype"], "vpc");
        assert_eq!(r.properties["cidr_block"], "10.0.0.0/16");
    }

    #[test]
    fn subnet_maps_with_containment_edge() {
        let subnet = aws_sdk_ec2::types::Subnet::builder()
            .subnet_id("subnet-1")
            .vpc_id("vpc-123")
            .availability_zone("us-east-1a")
            .cidr_block("10.0.1.0/24")
            .build();
        let (r, edge) = map_subnet(&subnet, "111111111111", "us-east-1");
        assert_eq!(r.properties["subtype"], "subnet");
        assert_eq!(r.properties["availability_zone"], "us-east-1a");
        let edge = edge.expect("subnet with vpc_id must produce edge");
        assert_eq!(edge.from_native_id, "vpc-123");
        assert_eq!(edge.to_native_id, "subnet-1");
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn security_group_maps_with_containment_edge() {
        let sg = aws_sdk_ec2::types::SecurityGroup::builder()
            .group_id("sg-9")
            .group_name("web")
            .vpc_id("vpc-123")
            .build();
        let (r, edge) = map_security_group(&sg, "111111111111", "us-east-1");
        assert_eq!(r.properties["subtype"], "security_group");
        assert_eq!(r.name, "web");
        assert_eq!(edge.unwrap().from_native_id, "vpc-123");
    }
}
