// ProvideErrorMetadata is one trait re-exported identically by every SDK
// crate; a single import brings `.code()` into scope for all three services.
use aws_sdk_cloudfront::error::ProvideErrorMetadata as _;
use aws_sdk_cloudfront::types::DistributionSummary;
use aws_sdk_elasticloadbalancingv2::types::{LoadBalancer, TargetGroup};
use aws_sdk_route53::types::{HostedZone, ResourceRecordSet};

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct EdgeNetworkCollector;

// ---------------------------------------------------------------------------
// ELBv2 Load Balancer → LoadBalancer
// ---------------------------------------------------------------------------

/// Maps an ELBv2 `LoadBalancer` to a `LoadBalancer` canonical resource.
///
/// Returns the resource plus an optional edge:
/// - `vpc_id →CONTAINS→ lb`
pub fn map_load_balancer(
    lb: &LoadBalancer,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let arn = lb.load_balancer_arn().unwrap_or_default();
    let name = lb.load_balancer_name().unwrap_or(arn);

    let scheme_str = lb.scheme().map(|s| s.as_str()).unwrap_or_default();
    let type_str = lb.r#type().map(|t| t.as_str()).unwrap_or_default();
    let dns_name = lb.dns_name().unwrap_or_default();
    let state_str = lb
        .state()
        .and_then(|s| s.code())
        .map(|c| c.as_str())
        .unwrap_or_default();

    let r = resource(
        CanonicalType::LoadBalancer,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "scheme": scheme_str,
            "type": type_str,
            "dns_name": dns_name,
            "state": state_str,
        }),
    );

    let edge = lb.vpc_id().filter(|v| !v.is_empty()).map(|vpc_id| Edge {
        from_native_id: vpc_id.into(),
        to_native_id: arn.into(),
        edge_type: EdgeType::Contains,
    });

    (r, edge)
}

// ---------------------------------------------------------------------------
// ELBv2 Target Group → LoadBalancer (subtype "target_group")
// ---------------------------------------------------------------------------

/// Maps an ELBv2 `TargetGroup` plus its registered `target_ids` to a
/// `LoadBalancer` canonical resource with `properties.subtype = "target_group"`.
///
/// Edges emitted:
/// - each lb arn in `tg.load_balancer_arns` →ROUTES_TO→ tg
/// - tg →ROUTES_TO→ each target id in `target_ids`
pub fn map_target_group(
    tg: &TargetGroup,
    target_ids: &[String],
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Vec<Edge>) {
    let tg_arn = tg.target_group_arn().unwrap_or_default();
    let name = tg.target_group_name().unwrap_or(tg_arn);

    let protocol_str = tg.protocol().map(|p| p.as_str()).unwrap_or_default();
    let port = tg.port().unwrap_or(0);
    let target_type_str = tg.target_type().map(|t| t.as_str()).unwrap_or_default();
    let health_check_path = tg.health_check_path().unwrap_or_default();

    let r = resource(
        CanonicalType::LoadBalancer,
        tg_arn,
        name,
        account_id,
        region,
        serde_json::json!({
            "subtype": "target_group",
            "protocol": protocol_str,
            "port": port,
            "target_type": target_type_str,
            "health_check_path": health_check_path,
        }),
    );

    let mut edges: Vec<Edge> = Vec::new();

    // lb arn →ROUTES_TO→ tg
    for lb_arn in tg.load_balancer_arns() {
        if !lb_arn.is_empty() {
            edges.push(Edge {
                from_native_id: lb_arn.into(),
                to_native_id: tg_arn.into(),
                edge_type: EdgeType::RoutesTo,
            });
        }
    }

    // tg →ROUTES_TO→ each target id
    for target_id in target_ids {
        if !target_id.is_empty() {
            edges.push(Edge {
                from_native_id: tg_arn.into(),
                to_native_id: target_id.clone(),
                edge_type: EdgeType::RoutesTo,
            });
        }
    }

    (r, edges)
}

// ---------------------------------------------------------------------------
// CloudFront Distribution → Cdn
// ---------------------------------------------------------------------------

/// Maps a CloudFront `DistributionSummary` to a `Cdn` canonical resource.
///
/// `origins` (list of origin domain names) is stored in properties.
/// Cross-resource edges (cdn →ROUTES_TO→ origin) are inferred in Task 7 edge
/// inference — NOT emitted here.
pub fn map_distribution(
    dist: &DistributionSummary,
    account_id: &str,
    region: &str,
) -> CanonicalResource {
    let arn = dist.arn();
    let domain_name = dist.domain_name();

    let origin_domains: Vec<&str> = dist
        .origins()
        .map(|o| o.items().iter().map(|orig| orig.domain_name()).collect())
        .unwrap_or_default();

    resource(
        CanonicalType::Cdn,
        arn,
        domain_name,
        account_id,
        region,
        serde_json::json!({
            "domain_name": domain_name,
            "enabled": dist.enabled(),
            "origins": origin_domains,
        }),
    )
}

// ---------------------------------------------------------------------------
// Route 53 Hosted Zone → Dns
// ---------------------------------------------------------------------------

/// Maps a Route 53 `HostedZone` to a `Dns` canonical resource.
/// No edges are emitted here; record CONTAINS is emitted by `map_record_set`.
pub fn map_hosted_zone(zone: &HostedZone, account_id: &str, region: &str) -> CanonicalResource {
    let zone_id = zone.id();
    let zone_name = zone.name();
    let private = zone.config().map(|c| c.private_zone()).unwrap_or(false);
    let record_count = zone.resource_record_set_count().unwrap_or(0);

    resource(
        CanonicalType::Dns,
        zone_id,
        zone_name,
        account_id,
        region,
        serde_json::json!({
            "zone_name": zone_name,
            "private": private,
            "record_count": record_count,
        }),
    )
}

// ---------------------------------------------------------------------------
// Route 53 Resource Record Set → Dns (subtype "record")
// ---------------------------------------------------------------------------

/// Maps a Route 53 `ResourceRecordSet` to a `Dns` canonical resource with
/// `properties.subtype = "record"`.
///
/// `native_id` = `{zone_id}/{record_name}/{type}`
///
/// Edges emitted:
/// - zone →CONTAINS→ record
///
/// Record →ROUTES_TO→ alias target resolution is deferred to Task 7 inference.
pub fn map_record_set(
    zone_id: &str,
    rrs: &ResourceRecordSet,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Edge) {
    // Route 53 returns FQDNs with trailing dots; strip them so native_ids and
    // targets compare cleanly against LB/CloudFront domain names (Task 7).
    let record_name = rrs.name().trim_end_matches('.');
    let record_type = rrs.r#type().as_str();
    let native_id = format!("{zone_id}/{record_name}/{record_type}");

    let ttl = rrs.ttl().unwrap_or(0);

    // Collect values: either alias dns_name or resource record values.
    let targets: Vec<serde_json::Value> = if let Some(alias) = rrs.alias_target() {
        vec![serde_json::Value::String(
            alias.dns_name().trim_end_matches('.').to_owned(),
        )]
    } else {
        rrs.resource_records()
            .iter()
            .filter_map(|rr| {
                let v = rr.value();
                if v.is_empty() {
                    None
                } else {
                    Some(serde_json::Value::String(v.to_owned()))
                }
            })
            .collect()
    };

    let r = resource(
        CanonicalType::Dns,
        native_id.as_str(),
        format!("{record_name} {record_type}"),
        account_id,
        region,
        serde_json::json!({
            "subtype": "record",
            "type": record_type,
            "ttl": ttl,
            "targets": targets,
        }),
    );

    // zone →CONTAINS→ record
    let contains_edge = Edge {
        from_native_id: zone_id.into(),
        to_native_id: native_id,
        edge_type: EdgeType::Contains,
    };

    (r, contains_edge)
}

// ---------------------------------------------------------------------------
// Collector impl
// ---------------------------------------------------------------------------

#[async_trait::async_trait]
impl Collector for EdgeNetworkCollector {
    fn name(&self) -> &'static str {
        "edge_network"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        // ---------------------------------------------------------------
        // ELBv2: describe_load_balancers — paginated via marker
        // ---------------------------------------------------------------
        let elbv2 = clients.elbv2();
        let mut marker: Option<String> = None;
        loop {
            let resp = elbv2
                .describe_load_balancers()
                .set_marker(marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for lb in resp.load_balancers() {
                let (r, edge) = map_load_balancer(lb, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(edge);
            }

            marker = resp.next_marker().map(str::to_owned);
            if marker.is_none() {
                break;
            }
        }

        // ---------------------------------------------------------------
        // ELBv2: describe_target_groups — paginated via marker
        // Per-tg describe_target_health (warn+skip on failure)
        // ---------------------------------------------------------------
        let mut tg_marker: Option<String> = None;
        loop {
            let resp = elbv2
                .describe_target_groups()
                .set_marker(tg_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for tg in resp.target_groups() {
                let tg_arn = tg.target_group_arn().unwrap_or_default();

                // Gather target ids from describe_target_health — warn+skip on failure
                let target_ids: Vec<String> = match elbv2
                    .describe_target_health()
                    .target_group_arn(tg_arn)
                    .send()
                    .await
                {
                    Ok(health_resp) => health_resp
                        .target_health_descriptions()
                        .iter()
                        .filter_map(|desc| desc.target().and_then(|t| t.id()).map(str::to_owned))
                        .collect(),
                    Err(e) => {
                        tracing::warn!(
                            target_group_arn = %tg_arn,
                            error = %e,
                            "describe_target_health failed; skipping target edges for this group"
                        );
                        Vec::new()
                    }
                };

                let (r, edges) = map_target_group(tg, &target_ids, &account.account_id, region);
                out.resources.push(r);
                out.edges.extend(edges);
            }

            tg_marker = resp.next_marker().map(str::to_owned);
            if tg_marker.is_none() {
                break;
            }
        }

        // ---------------------------------------------------------------
        // CloudFront: list_distributions — paginated via marker
        // CloudFront is a global service; region for naming purposes only.
        // ---------------------------------------------------------------
        let cf = clients.cloudfront();
        let mut cf_marker: Option<String> = None;
        loop {
            let mut req = cf.list_distributions();
            if let Some(m) = &cf_marker {
                req = req.marker(m);
            }
            let resp = req.send().await.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;

            let dist_list = resp.distribution_list();
            let items = dist_list.map(|d| d.items()).unwrap_or_default();
            for dist in items {
                let r = map_distribution(dist, &account.account_id, region);
                out.resources.push(r);
            }

            // Advance marker
            let is_truncated = dist_list.map(|d| d.is_truncated()).unwrap_or(false);
            cf_marker = if is_truncated {
                dist_list.and_then(|d| d.next_marker()).map(str::to_owned)
            } else {
                None
            };
            if cf_marker.is_none() {
                break;
            }
        }

        // ---------------------------------------------------------------
        // Route 53: list_hosted_zones — paginated via marker
        // Per-zone list_resource_record_sets (first page only)
        // ---------------------------------------------------------------
        let r53 = clients.route53();
        let mut zone_marker: Option<String> = None;
        loop {
            let resp = r53
                .list_hosted_zones()
                .set_marker(zone_marker.clone())
                .send()
                .await
                .map_err(|e| {
                    classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
                })?;

            for zone in resp.hosted_zones() {
                let zone_id = zone.id();
                let zone_resource = map_hosted_zone(zone, &account.account_id, region);
                out.resources.push(zone_resource);

                // M2-scale: first page of records per zone
                match r53
                    .list_resource_record_sets()
                    .hosted_zone_id(zone_id)
                    .send()
                    .await
                {
                    Ok(records_resp) => {
                        for rrs in records_resp.resource_record_sets() {
                            let (record_resource, contains_edge) =
                                map_record_set(zone_id, rrs, &account.account_id, region);
                            out.resources.push(record_resource);
                            out.edges.push(contains_edge);
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            zone_id = %zone_id,
                            error = %e,
                            "list_resource_record_sets failed; skipping records for this zone"
                        );
                    }
                }
            }

            zone_marker = if resp.is_truncated() {
                resp.next_marker().map(str::to_owned)
            } else {
                None
            };
            if zone_marker.is_none() {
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
    // Load Balancer tests
    // -----------------------------------------------------------------------

    #[test]
    fn load_balancer_maps_with_vpc_contains_edge() {
        let lb = aws_sdk_elasticloadbalancingv2::types::LoadBalancer::builder()
            .load_balancer_arn("arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc123")
            .load_balancer_name("my-alb")
            .scheme(aws_sdk_elasticloadbalancingv2::types::LoadBalancerSchemeEnum::InternetFacing)
            .r#type(aws_sdk_elasticloadbalancingv2::types::LoadBalancerTypeEnum::Application)
            .dns_name("my-alb-123456789.us-east-1.elb.amazonaws.com")
            .vpc_id("vpc-alb-001")
            .state(
                aws_sdk_elasticloadbalancingv2::types::LoadBalancerState::builder()
                    .code(aws_sdk_elasticloadbalancingv2::types::LoadBalancerStateEnum::Active)
                    .build(),
            )
            .build();

        let (r, edge) = map_load_balancer(&lb, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::LoadBalancer);
        assert_eq!(
            r.native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc123"
        );
        assert_eq!(r.name, "my-alb");
        assert_eq!(r.properties["scheme"], "internet-facing");
        assert_eq!(r.properties["type"], "application");
        assert_eq!(
            r.properties["dns_name"],
            "my-alb-123456789.us-east-1.elb.amazonaws.com"
        );
        assert_eq!(r.properties["state"], "active");

        let edge = edge.expect("expected CONTAINS edge for LB");
        assert_eq!(edge.from_native_id, "vpc-alb-001");
        assert_eq!(
            edge.to_native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc123"
        );
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn load_balancer_without_vpc_emits_no_edge() {
        let lb = aws_sdk_elasticloadbalancingv2::types::LoadBalancer::builder()
            .load_balancer_arn(
                "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/lb2/def456",
            )
            .load_balancer_name("lb2")
            .build();

        let (_r, edge) = map_load_balancer(&lb, "111111111111", "us-east-1");
        assert!(edge.is_none(), "no CONTAINS edge when vpc_id absent");
    }

    // -----------------------------------------------------------------------
    // Target Group tests
    // -----------------------------------------------------------------------

    #[test]
    fn target_group_emits_lb_to_tg_and_tg_to_target_edges() {
        let tg = aws_sdk_elasticloadbalancingv2::types::TargetGroup::builder()
            .target_group_arn("arn:aws:elasticloadbalancing:us-east-1:111111111111:targetgroup/my-tg/abc")
            .target_group_name("my-tg")
            .protocol(aws_sdk_elasticloadbalancingv2::types::ProtocolEnum::Http)
            .port(80)
            .target_type(aws_sdk_elasticloadbalancingv2::types::TargetTypeEnum::Instance)
            .health_check_path("/health")
            .load_balancer_arns("arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc123")
            .build();

        let target_ids = vec!["i-0abc001".to_string(), "i-0abc002".to_string()];
        let (r, edges) = map_target_group(&tg, &target_ids, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::LoadBalancer);
        assert_eq!(
            r.native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:targetgroup/my-tg/abc"
        );
        assert_eq!(r.properties["subtype"], "target_group");
        assert_eq!(r.properties["protocol"], "HTTP");
        assert_eq!(r.properties["port"], 80);
        assert_eq!(r.properties["target_type"], "instance");
        assert_eq!(r.properties["health_check_path"], "/health");

        // lb →ROUTES_TO→ tg
        let lb_to_tg = edges
            .iter()
            .find(|e| {
                e.edge_type == EdgeType::RoutesTo
                    && e.from_native_id.contains("my-alb")
                    && e.to_native_id.contains("my-tg")
            })
            .expect("expected lb→tg ROUTES_TO edge");
        assert_eq!(
            lb_to_tg.from_native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:loadbalancer/app/my-alb/abc123"
        );
        assert_eq!(
            lb_to_tg.to_native_id,
            "arn:aws:elasticloadbalancing:us-east-1:111111111111:targetgroup/my-tg/abc"
        );

        // tg →ROUTES_TO→ each target
        let tg_to_targets: Vec<_> = edges
            .iter()
            .filter(|e| e.edge_type == EdgeType::RoutesTo && e.from_native_id.contains("my-tg"))
            .collect();
        assert_eq!(tg_to_targets.len(), 2);
        let target_ids_in_edges: Vec<&str> = tg_to_targets
            .iter()
            .map(|e| e.to_native_id.as_str())
            .collect();
        assert!(target_ids_in_edges.contains(&"i-0abc001"));
        assert!(target_ids_in_edges.contains(&"i-0abc002"));
    }

    #[test]
    fn target_group_with_no_lb_and_no_targets_emits_no_edges() {
        let tg = aws_sdk_elasticloadbalancingv2::types::TargetGroup::builder()
            .target_group_arn(
                "arn:aws:elasticloadbalancing:us-east-1:111111111111:targetgroup/empty-tg/xyz",
            )
            .target_group_name("empty-tg")
            .build();

        let (_, edges) = map_target_group(&tg, &[], "111111111111", "us-east-1");
        assert!(edges.is_empty(), "no edges when no lb arns and no targets");
    }

    // -----------------------------------------------------------------------
    // CloudFront Distribution tests
    // -----------------------------------------------------------------------

    #[test]
    fn distribution_stores_origins_in_props_and_emits_no_edges() {
        let origins = aws_sdk_cloudfront::types::Origins::builder()
            .quantity(2)
            .items(
                aws_sdk_cloudfront::types::Origin::builder()
                    .id("origin-1")
                    .domain_name("my-alb.elb.amazonaws.com")
                    .build()
                    .expect("build origin"),
            )
            .items(
                aws_sdk_cloudfront::types::Origin::builder()
                    .id("origin-2")
                    .domain_name("my-bucket.s3.amazonaws.com")
                    .build()
                    .expect("build origin"),
            )
            .build()
            .expect("build origins");

        let dist = aws_sdk_cloudfront::types::DistributionSummary::builder()
            .id("EDFDVBD632BHDS5")
            .arn("arn:aws:cloudfront::111111111111:distribution/EDFDVBD632BHDS5")
            .status("Deployed")
            .last_modified_time(aws_sdk_cloudfront::primitives::DateTime::from_secs(0))
            .domain_name("d111111abcdef8.cloudfront.net")
            .comment("")
            .price_class(aws_sdk_cloudfront::types::PriceClass::PriceClass100)
            .enabled(true)
            .web_acl_id("")
            .http_version(aws_sdk_cloudfront::types::HttpVersion::Http2)
            .is_ipv6_enabled(false)
            .staging(false)
            .origins(origins)
            .build()
            .expect("build distribution summary");

        let r = map_distribution(&dist, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Cdn);
        assert_eq!(
            r.native_id,
            "arn:aws:cloudfront::111111111111:distribution/EDFDVBD632BHDS5"
        );
        assert_eq!(r.properties["domain_name"], "d111111abcdef8.cloudfront.net");
        assert_eq!(r.properties["enabled"], true);

        let origins_arr = r.properties["origins"]
            .as_array()
            .expect("origins should be an array");
        assert_eq!(origins_arr.len(), 2);
        let origin_strings: Vec<&str> = origins_arr.iter().filter_map(|v| v.as_str()).collect();
        assert!(origin_strings.contains(&"my-alb.elb.amazonaws.com"));
        assert!(origin_strings.contains(&"my-bucket.s3.amazonaws.com"));
    }

    // -----------------------------------------------------------------------
    // Route 53 Hosted Zone tests
    // -----------------------------------------------------------------------

    #[test]
    fn hosted_zone_maps_correctly() {
        let zone = aws_sdk_route53::types::HostedZone::builder()
            .id("/hostedzone/Z1D633PJN98FT9")
            .name("example.com.")
            .caller_reference("unique-ref")
            .resource_record_set_count(42)
            .config(
                aws_sdk_route53::types::HostedZoneConfig::builder()
                    .private_zone(false)
                    .build(),
            )
            .build()
            .expect("build hosted zone");

        let r = map_hosted_zone(&zone, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Dns);
        assert_eq!(r.native_id, "/hostedzone/Z1D633PJN98FT9");
        assert_eq!(r.name, "example.com.");
        assert_eq!(r.properties["zone_name"], "example.com.");
        assert_eq!(r.properties["private"], false);
        assert_eq!(r.properties["record_count"], 42);
    }

    // -----------------------------------------------------------------------
    // Route 53 Record Set tests
    // -----------------------------------------------------------------------

    #[test]
    fn record_set_emits_zone_contains_record_edge_and_targets_in_props() {
        let rr = aws_sdk_route53::types::ResourceRecord::builder()
            .value("192.0.2.1")
            .build()
            .expect("build resource record");

        let rrs = aws_sdk_route53::types::ResourceRecordSet::builder()
            .name("www.example.com.")
            .r#type(aws_sdk_route53::types::RrType::A)
            .ttl(300)
            .resource_records(rr)
            .build()
            .expect("build resource record set");

        let zone_id = "/hostedzone/Z1D633PJN98FT9";
        let (r, contains_edge) = map_record_set(zone_id, &rrs, "111111111111", "us-east-1");

        assert_eq!(r.canonical_type, CanonicalType::Dns);
        // Trailing dot stripped from the FQDN.
        assert_eq!(r.native_id, "/hostedzone/Z1D633PJN98FT9/www.example.com/A");
        assert_eq!(r.properties["subtype"], "record");
        assert_eq!(r.properties["type"], "A");
        assert_eq!(r.properties["ttl"], 300);

        let targets = r.properties["targets"]
            .as_array()
            .expect("targets should be array");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0], "192.0.2.1");

        // zone →CONTAINS→ record
        assert_eq!(contains_edge.from_native_id, zone_id);
        assert_eq!(
            contains_edge.to_native_id,
            "/hostedzone/Z1D633PJN98FT9/www.example.com/A"
        );
        assert_eq!(contains_edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn record_set_alias_target_stored_in_targets_props() {
        // Route 53 alias targets carry trailing dots; mapping must strip them.
        let alias = aws_sdk_route53::types::AliasTarget::builder()
            .hosted_zone_id("Z35SXDOTRQ7X7K")
            .dns_name("my-alb-123.us-east-1.elb.amazonaws.com.")
            .evaluate_target_health(false)
            .build()
            .expect("build alias target");

        let rrs = aws_sdk_route53::types::ResourceRecordSet::builder()
            .name("api.example.com.")
            .r#type(aws_sdk_route53::types::RrType::A)
            .alias_target(alias)
            .build()
            .expect("build alias resource record set");

        let zone_id = "/hostedzone/Z1D633PJN98FT9";
        let (r, _) = map_record_set(zone_id, &rrs, "111111111111", "us-east-1");

        let targets = r.properties["targets"]
            .as_array()
            .expect("targets should be array");
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0], "my-alb-123.us-east-1.elb.amazonaws.com");
    }
}
