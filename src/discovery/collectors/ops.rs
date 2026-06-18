use aws_sdk_appmesh::error::ProvideErrorMetadata as _;
use aws_sdk_appmesh::types::MeshRef;
use aws_sdk_cloudwatch::types::MetricAlarm;
use aws_sdk_elasticache::types::{CacheCluster, MultiAzStatus};
use aws_sdk_redshift::types::Cluster as RedshiftCluster;
use aws_sdk_sagemaker::types::EndpointSummary;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct OpsCollector;

/// Dimension names whose values are resource native-ids suitable for a
/// MONITORS edge.
const KNOWN_DIMENSION_NAMES: &[&str] = &["InstanceId", "DBInstanceIdentifier"];

/// For `DBInstanceIdentifier` dimensions, synthesize a full RDS ARN so the
/// MONITORS edge can land on the discovered RDS resource.
///
/// EC2 `InstanceId` values are already the native_id (e.g. `i-0abc123`).
/// RDS `DBInstanceIdentifier` values are bare names (e.g. `my-db`); the
/// native_id discovered by the RDS collector is the full ARN.
fn dimension_to_native_id(
    dim_name: &str,
    dim_value: &str,
    account_id: &str,
    region: &str,
) -> String {
    if dim_name == "DBInstanceIdentifier" {
        format!("arn:aws:rds:{region}:{account_id}:db:{dim_value}")
    } else {
        dim_value.to_owned()
    }
}

// ---------------------------------------------------------------------------
// CloudWatch Alarm → Monitoring
// ---------------------------------------------------------------------------

/// Maps a `MetricAlarm` to a `Monitoring` canonical resource.
///
/// Edges:
/// - alarm →MONITORS→ dimension value for each dimension whose name is in
///   `KNOWN_DIMENSION_NAMES` (e.g. InstanceId, DBInstanceIdentifier).
///   The to_native_id is the raw dimension value; the graph drops dangling
///   edges when the target hasn't been discovered.
pub fn map_alarm(
    alarm: &MetricAlarm,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Vec<Edge>) {
    let arn = alarm.alarm_arn().unwrap_or_default();
    let name = alarm.alarm_name().unwrap_or(arn);
    let metric_name = alarm.metric_name().unwrap_or_default();
    let namespace = alarm.namespace().unwrap_or_default();
    let threshold = alarm.threshold().unwrap_or(0.0);
    let comparison = alarm
        .comparison_operator()
        .map(|c| c.as_str())
        .unwrap_or_default();

    let r = resource(
        CanonicalType::Monitoring,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "metric_name": metric_name,
            "namespace": namespace,
            "threshold": threshold,
            "comparison": comparison,
        }),
    );

    let edges: Vec<Edge> = alarm
        .dimensions()
        .iter()
        .filter(|d| {
            d.name()
                .map(|n| KNOWN_DIMENSION_NAMES.contains(&n))
                .unwrap_or(false)
        })
        .filter_map(|d| {
            let name = d.name()?;
            let value = d.value()?;
            if value.is_empty() {
                return None;
            }
            Some((name, value))
        })
        .map(|(dim_name, dim_value)| Edge {
            from_native_id: arn.to_owned(),
            to_native_id: dimension_to_native_id(dim_name, dim_value, account_id, region),
            edge_type: EdgeType::Monitors,
        })
        .collect();

    (r, edges)
}

// ---------------------------------------------------------------------------
// ElastiCache Cluster → Cache
// ---------------------------------------------------------------------------

/// Maps an ElastiCache `CacheCluster` to a `Cache` canonical resource.
pub fn map_cache_cluster(
    cluster: &CacheCluster,
    account_id: &str,
    region: &str,
    rg_multi_az: &std::collections::HashMap<String, bool>,
) -> CanonicalResource {
    let cluster_id = cluster.cache_cluster_id().unwrap_or_default();
    // ARN may be absent on older API responses; use cluster id as fallback.
    let arn = cluster.arn().unwrap_or(cluster_id);
    let engine = cluster.engine().unwrap_or_default();
    let engine_version = cluster.engine_version().unwrap_or_default();
    let num_nodes = cluster.num_cache_nodes().unwrap_or(0);
    let node_type = cluster.cache_node_type().unwrap_or_default();
    // Multi-AZ is a replication-group property; standalone clusters are single-AZ.
    let multi_az = cluster
        .replication_group_id()
        .and_then(|id| rg_multi_az.get(id))
        .copied()
        .unwrap_or(false);

    resource(
        CanonicalType::Cache,
        arn,
        cluster_id,
        account_id,
        region,
        serde_json::json!({
            "engine": engine,
            "engine_version": engine_version,
            "num_nodes": num_nodes,
            "node_type": node_type,
            "multi_az": multi_az,
        }),
    )
}

// ---------------------------------------------------------------------------
// App Mesh → ServiceMesh
// ---------------------------------------------------------------------------

/// Maps an App Mesh `MeshRef` to a `ServiceMesh` canonical resource.
///
/// `list_meshes` returns lightweight `MeshRef` items without a status field;
/// full status requires `describe_mesh`. We store a placeholder here and
/// the graph accumulates it on future reconciliation runs if needed.
pub fn map_mesh(mesh: &MeshRef, account_id: &str, region: &str) -> CanonicalResource {
    let arn = mesh.arn();
    let name = mesh.mesh_name();

    resource(
        CanonicalType::ServiceMesh,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "status": "",
        }),
    )
}

// ---------------------------------------------------------------------------
// Redshift Cluster → DataWarehouse
// ---------------------------------------------------------------------------

/// Maps a Redshift `Cluster` to a `DataWarehouse` canonical resource.
///
/// Synthesizes an ARN if absent:
/// `arn:aws:redshift:{region}:{account_id}:cluster:{cluster_id}`
///
/// Edges:
/// - vpc_id →CONTAINS→ cluster (when vpc_id is present)
pub fn map_redshift_cluster(
    cluster: &RedshiftCluster,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let cluster_id = cluster.cluster_identifier().unwrap_or_default();
    let arn = cluster
        .cluster_namespace_arn()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("arn:aws:redshift:{region}:{account_id}:cluster:{cluster_id}"));

    let node_type = cluster.node_type().unwrap_or_default();
    let num_nodes = cluster.number_of_nodes().unwrap_or(0);
    let db_name = cluster.db_name().unwrap_or_default();

    let r = resource(
        CanonicalType::DataWarehouse,
        arn.as_str(),
        cluster_id,
        account_id,
        region,
        serde_json::json!({
            "node_type": node_type,
            "num_nodes": num_nodes,
            "db_name": db_name,
            "multi_az": cluster.multi_az().map(|s| s.eq_ignore_ascii_case("enabled")).unwrap_or(false),
        }),
    );

    let edge = cluster
        .vpc_id()
        .filter(|v| !v.is_empty())
        .map(|vpc_id| Edge {
            from_native_id: vpc_id.to_owned(),
            to_native_id: arn.clone(),
            edge_type: EdgeType::Contains,
        });

    (r, edge)
}

// ---------------------------------------------------------------------------
// SageMaker Endpoint → MlPlatform
// ---------------------------------------------------------------------------

/// Maps a SageMaker `EndpointSummary` to an `MlPlatform` canonical resource.
pub fn map_sagemaker_endpoint(
    endpoint: &EndpointSummary,
    account_id: &str,
    region: &str,
) -> CanonicalResource {
    let name = endpoint.endpoint_name().unwrap_or_default();
    let arn = endpoint.endpoint_arn().unwrap_or_default();
    let status = endpoint
        .endpoint_status()
        .map(|s| s.as_str())
        .unwrap_or_default();

    resource(
        CanonicalType::MlPlatform,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "status": status,
        }),
    )
}

// ---------------------------------------------------------------------------
// Collector impl
// ---------------------------------------------------------------------------

#[async_trait::async_trait]
impl Collector for OpsCollector {
    fn name(&self) -> &'static str {
        "ops"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        // -------------------------------------------------------------------
        // CloudWatch: describe_alarms (paginated via next_token)
        // -------------------------------------------------------------------
        let cw = clients.cloudwatch();
        let mut cw_token: Option<String> = None;
        loop {
            let resp = cw
                .describe_alarms()
                .set_next_token(cw_token.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for alarm in resp.metric_alarms() {
                let (r, edges) = map_alarm(alarm, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(edges);
            }

            cw_token = resp.next_token().map(str::to_owned);
            if cw_token.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // ElastiCache: describe_cache_clusters (paginated via marker)
        // -------------------------------------------------------------------
        let ec = clients.elasticache();
        // ElastiCache Multi-AZ lives on replication groups, not cache clusters.
        let mut rg_multi_az: std::collections::HashMap<String, bool> =
            std::collections::HashMap::new();
        let mut rg_marker: Option<String> = None;
        loop {
            let resp = ec
                .describe_replication_groups()
                .set_marker(rg_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;
            for rg in resp.replication_groups() {
                if let Some(id) = rg.replication_group_id() {
                    rg_multi_az.insert(
                        id.to_string(),
                        rg.multi_az() == Some(&MultiAzStatus::Enabled),
                    );
                }
            }
            rg_marker = resp.marker().map(str::to_owned);
            if rg_marker.is_none() {
                break;
            }
        }

        let mut ec_marker: Option<String> = None;
        loop {
            let resp = ec
                .describe_cache_clusters()
                .set_marker(ec_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for cluster in resp.cache_clusters() {
                let r = map_cache_cluster(cluster, &account.account_id, region, &rg_multi_az);
                out.resources.push(r);
            }

            ec_marker = resp.marker().map(str::to_owned);
            if ec_marker.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // App Mesh: list_meshes (paginated via next_token)
        // -------------------------------------------------------------------
        let mesh_client = clients.appmesh();
        let mut mesh_token: Option<String> = None;
        loop {
            let resp = mesh_client
                .list_meshes()
                .set_next_token(mesh_token.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for mesh_ref in resp.meshes() {
                let r = map_mesh(mesh_ref, &account.account_id, region);
                out.resources.push(r);
            }

            mesh_token = resp.next_token().map(str::to_owned);
            if mesh_token.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // Redshift: describe_clusters (paginated via marker)
        // -------------------------------------------------------------------
        let rs = clients.redshift();
        let mut rs_marker: Option<String> = None;
        loop {
            let resp = rs
                .describe_clusters()
                .set_marker(rs_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for cluster in resp.clusters() {
                let (r, edge) = map_redshift_cluster(cluster, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(edge);
            }

            rs_marker = resp.marker().map(str::to_owned);
            if rs_marker.is_none() {
                break;
            }
        }

        // -------------------------------------------------------------------
        // SageMaker: list_endpoints (first page only — no paginator available
        // in the same pattern as other services; SDK supports next_token but
        // the response type uses `next_token` field directly)
        // -------------------------------------------------------------------
        let sm = clients.sagemaker();
        // M2-scale: first page of SageMaker endpoints
        let sm_resp = sm.list_endpoints().send().await.map_err(|e| {
            classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
        })?;

        for endpoint in sm_resp.endpoints() {
            let r = map_sagemaker_endpoint(endpoint, &account.account_id, region);
            out.resources.push(r);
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
    // map_alarm tests
    // -----------------------------------------------------------------------

    #[test]
    fn alarm_maps_with_instance_monitors_edge() {
        let dim = aws_sdk_cloudwatch::types::Dimension::builder()
            .name("InstanceId")
            .value("i-0abc12345")
            .build();

        let alarm = aws_sdk_cloudwatch::types::MetricAlarm::builder()
            .alarm_arn("arn:aws:cloudwatch:us-east-1:111111111111:alarm:HighCPU")
            .alarm_name("HighCPU")
            .metric_name("CPUUtilization")
            .namespace("AWS/EC2")
            .threshold(80.0)
            .comparison_operator(
                aws_sdk_cloudwatch::types::ComparisonOperator::GreaterThanThreshold,
            )
            .dimensions(dim)
            .build();

        let (r, edges) = map_alarm(&alarm, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Monitoring);
        assert_eq!(
            r.native_id,
            "arn:aws:cloudwatch:us-east-1:111111111111:alarm:HighCPU"
        );
        assert_eq!(r.name, "HighCPU");
        assert_eq!(r.properties["metric_name"], "CPUUtilization");
        assert_eq!(r.properties["namespace"], "AWS/EC2");
        assert_eq!(r.properties["threshold"], 80.0);
        assert_eq!(r.properties["comparison"], "GreaterThanThreshold");

        assert_eq!(edges.len(), 1);
        assert_eq!(
            edges[0].from_native_id,
            "arn:aws:cloudwatch:us-east-1:111111111111:alarm:HighCPU"
        );
        assert_eq!(edges[0].to_native_id, "i-0abc12345");
        assert_eq!(edges[0].edge_type, EdgeType::Monitors);
    }

    #[test]
    fn alarm_with_unknown_dimension_emits_no_edge() {
        let dim = aws_sdk_cloudwatch::types::Dimension::builder()
            .name("UnknownDimension")
            .value("some-value")
            .build();

        let alarm = aws_sdk_cloudwatch::types::MetricAlarm::builder()
            .alarm_arn("arn:aws:cloudwatch:us-east-1:111111111111:alarm:OtherAlarm")
            .alarm_name("OtherAlarm")
            .dimensions(dim)
            .build();

        let (_, edges) = map_alarm(&alarm, "111111111111", "us-east-1");
        assert!(
            edges.is_empty(),
            "unknown dimension should not emit MONITORS edge"
        );
    }

    #[test]
    fn alarm_with_db_dimension_emits_monitors_edge_with_synthesized_rds_arn() {
        let dim = aws_sdk_cloudwatch::types::Dimension::builder()
            .name("DBInstanceIdentifier")
            .value("my-rds-db")
            .build();

        let alarm = aws_sdk_cloudwatch::types::MetricAlarm::builder()
            .alarm_arn("arn:aws:cloudwatch:us-east-1:111111111111:alarm:DBAlarm")
            .alarm_name("DBAlarm")
            .dimensions(dim)
            .build();

        let (_, edges) = map_alarm(&alarm, "111111111111", "us-east-1");
        assert_eq!(edges.len(), 1);
        // DBInstanceIdentifier dimension value is synthesized to a full RDS ARN
        // so the MONITORS edge can land on the discovered RDS resource.
        assert_eq!(
            edges[0].to_native_id,
            "arn:aws:rds:us-east-1:111111111111:db:my-rds-db"
        );
        assert_eq!(edges[0].edge_type, EdgeType::Monitors);
    }

    // -----------------------------------------------------------------------
    // map_cache_cluster tests
    // -----------------------------------------------------------------------

    #[test]
    fn cache_cluster_maps_correctly() {
        let cluster = aws_sdk_elasticache::types::CacheCluster::builder()
            .cache_cluster_id("my-redis-cluster")
            .arn("arn:aws:elasticache:us-east-1:111111111111:cluster:my-redis-cluster")
            .engine("redis")
            .engine_version("7.0.7")
            .num_cache_nodes(1)
            .cache_node_type("cache.t3.micro")
            .build();

        let r = map_cache_cluster(
            &cluster,
            "111111111111",
            "us-east-1",
            &std::collections::HashMap::new(),
        );

        assert_eq!(r.canonical_type, CanonicalType::Cache);
        assert_eq!(
            r.native_id,
            "arn:aws:elasticache:us-east-1:111111111111:cluster:my-redis-cluster"
        );
        assert_eq!(r.name, "my-redis-cluster");
        assert_eq!(r.properties["engine"], "redis");
        assert_eq!(r.properties["engine_version"], "7.0.7");
        assert_eq!(r.properties["num_nodes"], 1);
        assert_eq!(r.properties["node_type"], "cache.t3.micro");
    }

    #[test]
    fn cache_cluster_without_arn_uses_cluster_id() {
        let cluster = aws_sdk_elasticache::types::CacheCluster::builder()
            .cache_cluster_id("bare-cluster")
            .engine("memcached")
            .build();

        let r = map_cache_cluster(
            &cluster,
            "111111111111",
            "us-east-1",
            &std::collections::HashMap::new(),
        );
        assert_eq!(r.native_id, "bare-cluster");
    }

    #[test]
    fn cache_cluster_multi_az_from_replication_group() {
        let cluster = aws_sdk_elasticache::types::CacheCluster::builder()
            .cache_cluster_id("redis-1")
            .replication_group_id("rg-1")
            .cache_node_type("cache.r6g.large")
            .build();
        let mut map = std::collections::HashMap::new();
        map.insert("rg-1".to_string(), true);
        let r = map_cache_cluster(&cluster, "111111111111", "us-east-1", &map);
        assert_eq!(r.properties["multi_az"], true);

        let standalone = map_cache_cluster(
            &cluster,
            "111111111111",
            "us-east-1",
            &std::collections::HashMap::new(),
        );
        assert_eq!(standalone.properties["multi_az"], false);
    }

    // -----------------------------------------------------------------------
    // map_mesh tests
    // -----------------------------------------------------------------------

    #[test]
    fn mesh_maps_correctly() {
        // MeshRef (list_meshes response) does not carry a status field;
        // status is only available via describe_mesh. We store an empty
        // string placeholder.
        let mesh = aws_sdk_appmesh::types::MeshRef::builder()
            .arn("arn:aws:appmesh:us-east-1:111111111111:mesh/my-mesh")
            .mesh_name("my-mesh")
            .mesh_owner("111111111111")
            .resource_owner("111111111111")
            .created_at(aws_sdk_appmesh::primitives::DateTime::from_secs(0))
            .last_updated_at(aws_sdk_appmesh::primitives::DateTime::from_secs(0))
            .version(1)
            .build()
            .expect("build mesh ref");

        let r = map_mesh(&mesh, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::ServiceMesh);
        assert_eq!(
            r.native_id,
            "arn:aws:appmesh:us-east-1:111111111111:mesh/my-mesh"
        );
        assert_eq!(r.name, "my-mesh");
        assert_eq!(r.properties["status"], "");
    }

    // -----------------------------------------------------------------------
    // map_redshift_cluster tests
    // -----------------------------------------------------------------------

    #[test]
    fn redshift_cluster_maps_with_vpc_edge() {
        let cluster = aws_sdk_redshift::types::Cluster::builder()
            .cluster_identifier("my-warehouse")
            .cluster_namespace_arn("arn:aws:redshift:us-east-1:111111111111:namespace:abc-def")
            .node_type("dc2.large")
            .number_of_nodes(2)
            .db_name("warehouse")
            .vpc_id("vpc-rs-001")
            .build();

        let (r, edge) = map_redshift_cluster(&cluster, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::DataWarehouse);
        assert_eq!(
            r.native_id,
            "arn:aws:redshift:us-east-1:111111111111:namespace:abc-def"
        );
        assert_eq!(r.name, "my-warehouse");
        assert_eq!(r.properties["node_type"], "dc2.large");
        assert_eq!(r.properties["num_nodes"], 2);
        assert_eq!(r.properties["db_name"], "warehouse");

        let edge = edge.expect("expected CONTAINS edge");
        assert_eq!(edge.from_native_id, "vpc-rs-001");
        assert_eq!(
            edge.to_native_id,
            "arn:aws:redshift:us-east-1:111111111111:namespace:abc-def"
        );
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn redshift_cluster_synthesizes_arn_when_absent() {
        let cluster = aws_sdk_redshift::types::Cluster::builder()
            .cluster_identifier("no-arn-cluster")
            .node_type("ra3.xlplus")
            .build();

        let (r, _) = map_redshift_cluster(&cluster, "111111111111", "us-east-1");
        assert_eq!(
            r.native_id,
            "arn:aws:redshift:us-east-1:111111111111:cluster:no-arn-cluster"
        );
    }

    #[test]
    fn redshift_cluster_records_multi_az() {
        let cluster = aws_sdk_redshift::types::Cluster::builder()
            .cluster_identifier("wh1")
            .node_type("ra3.xlplus")
            .number_of_nodes(2)
            .multi_az("Enabled")
            .build();
        let (r, _) = map_redshift_cluster(&cluster, "111111111111", "us-east-1");
        assert_eq!(r.properties["multi_az"], true);

        let single = aws_sdk_redshift::types::Cluster::builder()
            .cluster_identifier("wh2")
            .build();
        let (r2, _) = map_redshift_cluster(&single, "111111111111", "us-east-1");
        assert_eq!(r2.properties["multi_az"], false);
    }

    // -----------------------------------------------------------------------
    // map_sagemaker_endpoint tests
    // -----------------------------------------------------------------------

    #[test]
    fn sagemaker_endpoint_maps_correctly() {
        let endpoint = aws_sdk_sagemaker::types::EndpointSummary::builder()
            .endpoint_name("my-model-endpoint")
            .endpoint_arn("arn:aws:sagemaker:us-east-1:111111111111:endpoint/my-model-endpoint")
            .endpoint_status(aws_sdk_sagemaker::types::EndpointStatus::InService)
            .creation_time(aws_sdk_sagemaker::primitives::DateTime::from_secs(0))
            .last_modified_time(aws_sdk_sagemaker::primitives::DateTime::from_secs(0))
            .build();

        let r = map_sagemaker_endpoint(&endpoint, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::MlPlatform);
        assert_eq!(
            r.native_id,
            "arn:aws:sagemaker:us-east-1:111111111111:endpoint/my-model-endpoint"
        );
        assert_eq!(r.name, "my-model-endpoint");
        assert_eq!(r.properties["status"], "InService");
    }
}
