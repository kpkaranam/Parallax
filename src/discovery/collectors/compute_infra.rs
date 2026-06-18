use aws_sdk_ec2::error::ProvideErrorMetadata as _;
use aws_sdk_ec2::types::Instance;
use aws_sdk_eks::types::{Cluster, Nodegroup};

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct ComputeInfraCollector;

// ---------------------------------------------------------------------------
// Predicate: active instance filter
// ---------------------------------------------------------------------------

/// Returns `true` when the instance should be included in discovery.
/// Terminated and shutting-down instances are excluded because they no longer
/// represent live infrastructure.
pub fn is_active_instance(instance: &Instance) -> bool {
    !matches!(
        instance.state().and_then(|s| s.name()).map(|n| n.as_str()),
        Some("terminated") | Some("shutting-down")
    )
}

// ---------------------------------------------------------------------------
// EC2 Instance → VirtualMachine
// ---------------------------------------------------------------------------

/// Maps an EC2 `Instance` to a `VirtualMachine` canonical resource.
///
/// Returns the resource plus a (potentially empty) vec of edges:
/// - `vpc_id →CONTAINS→ instance`
/// - one `sg_id →ALLOWS→ instance` per attached security group
pub fn map_instance(
    instance: &Instance,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Vec<Edge>) {
    let instance_id = instance.instance_id().unwrap_or_default();

    // Name = value of the "Name" tag, or fall back to instance_id.
    let name = instance
        .tags()
        .iter()
        .find(|t| t.key() == Some("Name"))
        .and_then(|t| t.value())
        .unwrap_or(instance_id);

    let state_str = instance
        .state()
        .and_then(|s| s.name())
        .map(|n| n.as_str())
        .unwrap_or_default();

    let r = resource(
        CanonicalType::VirtualMachine,
        instance_id,
        name,
        account_id,
        region,
        serde_json::json!({
            "instance_type": instance.instance_type().map(|t| t.as_str()).unwrap_or_default(),
            "state": state_str,
            "private_ip": instance.private_ip_address().unwrap_or_default(),
            "public_ip": instance.public_ip_address().unwrap_or_default(),
        }),
    );

    let mut edges: Vec<Edge> = Vec::new();

    // vpc_id →CONTAINS→ instance
    if let Some(vpc_id) = instance.vpc_id().filter(|v| !v.is_empty()) {
        edges.push(Edge {
            from_native_id: vpc_id.into(),
            to_native_id: instance_id.into(),
            edge_type: EdgeType::Contains,
        });
    }

    // sg_id →ALLOWS→ instance (one per attached security group)
    for sg in instance.security_groups() {
        if let Some(sg_id) = sg.group_id().filter(|id| !id.is_empty()) {
            edges.push(Edge {
                from_native_id: sg_id.into(),
                to_native_id: instance_id.into(),
                edge_type: EdgeType::Allows,
            });
        }
    }

    (r, edges)
}

// ---------------------------------------------------------------------------
// EKS Cluster → ContainerCluster
// ---------------------------------------------------------------------------

/// Maps an EKS `Cluster` to a `ContainerCluster` canonical resource.
///
/// Returns the resource plus an optional edge:
/// - `vpc_id →CONTAINS→ cluster`
pub fn map_eks_cluster(
    cluster: &Cluster,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let arn = cluster.arn().unwrap_or_default();
    let name = cluster.name().unwrap_or(arn);

    let status_str = cluster.status().map(|s| s.as_str()).unwrap_or_default();

    let r = resource(
        CanonicalType::ContainerCluster,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "version": cluster.version().unwrap_or_default(),
            "status": status_str,
            "endpoint": cluster.endpoint().unwrap_or_default(),
        }),
    );

    let edge = cluster
        .resources_vpc_config()
        .and_then(|v| v.vpc_id())
        .filter(|v| !v.is_empty())
        .map(|vpc_id| Edge {
            from_native_id: vpc_id.into(),
            to_native_id: arn.into(),
            edge_type: EdgeType::Contains,
        });

    (r, edge)
}

// ---------------------------------------------------------------------------
// EKS Nodegroup → ContainerCluster
// ---------------------------------------------------------------------------

/// Maps an EKS `Nodegroup` to a `ContainerCluster` canonical resource.
///
/// `cluster_arn` is the ARN of the parent cluster, used to emit a
/// `cluster →CONTAINS→ nodegroup` edge.
pub fn map_nodegroup(
    cluster_arn: &str,
    nodegroup: &Nodegroup,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Edge) {
    let nodegroup_arn = nodegroup.nodegroup_arn().unwrap_or_default();
    let nodegroup_name = nodegroup.nodegroup_name().unwrap_or(nodegroup_arn);

    let status_str = nodegroup.status().map(|s| s.as_str()).unwrap_or_default();

    let instance_types: Vec<&str> = nodegroup
        .instance_types()
        .iter()
        .map(|s| s.as_str())
        .collect();

    let (desired, min, max) = nodegroup
        .scaling_config()
        .map(|sc| {
            (
                sc.desired_size().unwrap_or(0),
                sc.min_size().unwrap_or(0),
                sc.max_size().unwrap_or(0),
            )
        })
        .unwrap_or((0, 0, 0));

    let r = resource(
        CanonicalType::ContainerCluster,
        nodegroup_arn,
        nodegroup_name,
        account_id,
        region,
        serde_json::json!({
            "instance_types": instance_types,
            "desired_size": desired,
            "min_size": min,
            "max_size": max,
            "status": status_str,
        }),
    );

    let edge = Edge {
        from_native_id: cluster_arn.into(),
        to_native_id: nodegroup_arn.into(),
        edge_type: EdgeType::Contains,
    };

    (r, edge)
}

// ---------------------------------------------------------------------------
// Collector impl
// ---------------------------------------------------------------------------

#[async_trait::async_trait]
impl Collector for ComputeInfraCollector {
    fn name(&self) -> &'static str {
        "compute_infra"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        // ---------------------------------------------------------------
        // EC2: describe_instances — paginated via next_token
        // ---------------------------------------------------------------
        let ec2 = clients.ec2();
        let mut next_token: Option<String> = None;
        loop {
            let resp = ec2
                .describe_instances()
                .set_next_token(next_token.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for reservation in resp.reservations() {
                for instance in reservation.instances() {
                    if !is_active_instance(instance) {
                        continue;
                    }
                    let (r, edges) = map_instance(instance, &account.account_id, region);
                    out.resources.push(r);
                    out.edges.extend(edges);
                }
            }

            next_token = resp.next_token().map(str::to_owned);
            if next_token.is_none() {
                break;
            }
        }

        // ---------------------------------------------------------------
        // EKS: list_clusters → describe_cluster + list_nodegroups → describe_nodegroup
        // ---------------------------------------------------------------
        let eks = clients.eks();
        let mut cluster_next_token: Option<String> = None;
        loop {
            let list_resp = eks
                .list_clusters()
                .set_next_token(cluster_next_token.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for cluster_name in list_resp.clusters() {
                // Per-cluster describe — warn and skip on failure.
                let describe_resp = match eks.describe_cluster().name(cluster_name).send().await {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::warn!(cluster = %cluster_name, error = %e,
                            "describe_cluster failed; skipping");
                        continue;
                    }
                };

                let cluster_arn = if let Some(c) = describe_resp.cluster() {
                    let (r, edge) = map_eks_cluster(c, &account.account_id, region);
                    let arn = r.native_id.clone();
                    out.resources.push(r);
                    out.edges.extend(edge);
                    arn
                } else {
                    tracing::warn!(cluster = %cluster_name, "describe_cluster returned no cluster; skipping");
                    continue;
                };

                // list_nodegroups for this cluster — paginated
                let mut ng_next_token: Option<String> = None;
                loop {
                    let ng_list = match eks
                        .list_nodegroups()
                        .cluster_name(cluster_name)
                        .set_next_token(ng_next_token.clone())
                        .send()
                        .await
                    {
                        Ok(r) => r,
                        Err(e) => {
                            tracing::warn!(cluster = %cluster_name, error = %e,
                                "list_nodegroups failed; skipping nodegroups for this cluster");
                            break;
                        }
                    };

                    for ng_name in ng_list.nodegroups() {
                        let ng_resp = match eks
                            .describe_nodegroup()
                            .cluster_name(cluster_name)
                            .nodegroup_name(ng_name)
                            .send()
                            .await
                        {
                            Ok(r) => r,
                            Err(e) => {
                                tracing::warn!(
                                    cluster = %cluster_name,
                                    nodegroup = %ng_name,
                                    error = %e,
                                    "describe_nodegroup failed; skipping"
                                );
                                continue;
                            }
                        };

                        if let Some(ng) = ng_resp.nodegroup() {
                            let (r, edge) =
                                map_nodegroup(&cluster_arn, ng, &account.account_id, region);
                            out.resources.push(r);
                            out.edges.push(edge);
                        }
                    }

                    ng_next_token = ng_list.next_token().map(str::to_owned);
                    if ng_next_token.is_none() {
                        break;
                    }
                }
            }

            cluster_next_token = list_resp.next_token().map(str::to_owned);
            if cluster_next_token.is_none() {
                break;
            }
        }

        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, EdgeType};

    // -----------------------------------------------------------------------
    // EC2 Instance tests
    // -----------------------------------------------------------------------

    #[test]
    fn instance_maps_with_vpc_and_sg_edges() {
        let instance = aws_sdk_ec2::types::Instance::builder()
            .instance_id("i-0abc123")
            .instance_type(aws_sdk_ec2::types::InstanceType::T3Micro)
            .state(
                aws_sdk_ec2::types::InstanceState::builder()
                    .name(aws_sdk_ec2::types::InstanceStateName::Running)
                    .build(),
            )
            .vpc_id("vpc-aaa")
            .private_ip_address("10.0.1.5")
            .public_ip_address("52.1.2.3")
            .security_groups(
                aws_sdk_ec2::types::GroupIdentifier::builder()
                    .group_id("sg-111")
                    .build(),
            )
            .security_groups(
                aws_sdk_ec2::types::GroupIdentifier::builder()
                    .group_id("sg-222")
                    .build(),
            )
            .tags(
                aws_sdk_ec2::types::Tag::builder()
                    .key("Name")
                    .value("web-server")
                    .build(),
            )
            .build();

        let (r, edges) = map_instance(&instance, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::VirtualMachine);
        assert_eq!(r.native_id, "i-0abc123");
        assert_eq!(r.name, "web-server");
        assert_eq!(r.properties["instance_type"], "t3.micro");
        assert_eq!(r.properties["state"], "running");
        assert_eq!(r.properties["private_ip"], "10.0.1.5");
        assert_eq!(r.properties["public_ip"], "52.1.2.3");

        // vpc CONTAINS edge
        let vpc_edge = edges
            .iter()
            .find(|e| e.edge_type == EdgeType::Contains)
            .expect("expected CONTAINS edge");
        assert_eq!(vpc_edge.from_native_id, "vpc-aaa");
        assert_eq!(vpc_edge.to_native_id, "i-0abc123");

        // two ALLOWS edges
        let allows: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::Allows)
            .collect();
        assert_eq!(allows.len(), 2);
        let sg_ids: Vec<&str> = allows.iter().map(|e| e.from_native_id.as_str()).collect();
        assert!(sg_ids.contains(&"sg-111"));
        assert!(sg_ids.contains(&"sg-222"));
        // all ALLOWS edges point at the instance
        for e in &allows {
            assert_eq!(e.to_native_id, "i-0abc123");
        }
    }

    #[test]
    fn instance_name_falls_back_to_instance_id_when_no_name_tag() {
        let instance = aws_sdk_ec2::types::Instance::builder()
            .instance_id("i-nametag")
            .state(
                aws_sdk_ec2::types::InstanceState::builder()
                    .name(aws_sdk_ec2::types::InstanceStateName::Running)
                    .build(),
            )
            .build();
        let (r, _) = map_instance(&instance, "111111111111", "us-east-1");
        assert_eq!(r.name, "i-nametag");
    }

    #[test]
    fn terminated_instance_is_not_active() {
        let instance = aws_sdk_ec2::types::Instance::builder()
            .instance_id("i-dead")
            .state(
                aws_sdk_ec2::types::InstanceState::builder()
                    .name(aws_sdk_ec2::types::InstanceStateName::Terminated)
                    .build(),
            )
            .build();
        assert!(!is_active_instance(&instance));
    }

    #[test]
    fn shutting_down_instance_is_not_active() {
        let instance = aws_sdk_ec2::types::Instance::builder()
            .instance_id("i-shutting")
            .state(
                aws_sdk_ec2::types::InstanceState::builder()
                    .name(aws_sdk_ec2::types::InstanceStateName::ShuttingDown)
                    .build(),
            )
            .build();
        assert!(!is_active_instance(&instance));
    }

    #[test]
    fn running_instance_is_active() {
        let instance = aws_sdk_ec2::types::Instance::builder()
            .instance_id("i-running")
            .state(
                aws_sdk_ec2::types::InstanceState::builder()
                    .name(aws_sdk_ec2::types::InstanceStateName::Running)
                    .build(),
            )
            .build();
        assert!(is_active_instance(&instance));
    }

    // -----------------------------------------------------------------------
    // EKS Cluster tests
    // -----------------------------------------------------------------------

    #[test]
    fn eks_cluster_maps_with_vpc_edge() {
        let cluster = aws_sdk_eks::types::Cluster::builder()
            .arn("arn:aws:eks:us-east-1:111111111111:cluster/my-cluster")
            .name("my-cluster")
            .version("1.29")
            .status(aws_sdk_eks::types::ClusterStatus::Active)
            .endpoint("https://AAAAAAAAAAAA.gr7.us-east-1.eks.amazonaws.com")
            .resources_vpc_config(
                aws_sdk_eks::types::VpcConfigResponse::builder()
                    .vpc_id("vpc-eks-001")
                    .build(),
            )
            .build();

        let (r, edge) = map_eks_cluster(&cluster, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::ContainerCluster);
        assert_eq!(
            r.native_id,
            "arn:aws:eks:us-east-1:111111111111:cluster/my-cluster"
        );
        assert_eq!(r.name, "my-cluster");
        assert_eq!(r.properties["version"], "1.29");
        assert_eq!(r.properties["status"], "ACTIVE");

        let edge = edge.expect("expected CONTAINS edge for EKS cluster");
        assert_eq!(edge.from_native_id, "vpc-eks-001");
        assert_eq!(
            edge.to_native_id,
            "arn:aws:eks:us-east-1:111111111111:cluster/my-cluster"
        );
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    // -----------------------------------------------------------------------
    // EKS Nodegroup tests
    // -----------------------------------------------------------------------

    #[test]
    fn nodegroup_maps_with_cluster_contains_edge() {
        let cluster_arn = "arn:aws:eks:us-east-1:111111111111:cluster/my-cluster";
        let nodegroup = aws_sdk_eks::types::Nodegroup::builder()
            .nodegroup_arn(
                "arn:aws:eks:us-east-1:111111111111:nodegroup/my-cluster/ng-workers/abc123",
            )
            .nodegroup_name("ng-workers")
            .cluster_name("my-cluster")
            .status(aws_sdk_eks::types::NodegroupStatus::Active)
            .instance_types("t3.medium")
            .scaling_config(
                aws_sdk_eks::types::NodegroupScalingConfig::builder()
                    .desired_size(3)
                    .min_size(1)
                    .max_size(10)
                    .build(),
            )
            .build();

        let (r, edge) = map_nodegroup(cluster_arn, &nodegroup, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::ContainerCluster);
        assert_eq!(
            r.native_id,
            "arn:aws:eks:us-east-1:111111111111:nodegroup/my-cluster/ng-workers/abc123"
        );
        assert_eq!(r.name, "ng-workers");
        assert_eq!(r.properties["desired_size"], 3);
        assert_eq!(r.properties["min_size"], 1);
        assert_eq!(r.properties["max_size"], 10);
        assert_eq!(r.properties["status"], "ACTIVE");

        // cluster →CONTAINS→ nodegroup
        assert_eq!(edge.from_native_id, cluster_arn);
        assert_eq!(
            edge.to_native_id,
            "arn:aws:eks:us-east-1:111111111111:nodegroup/my-cluster/ng-workers/abc123"
        );
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }
}
