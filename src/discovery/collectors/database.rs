use aws_sdk_dynamodb::error::ProvideErrorMetadata as _;
use aws_sdk_rds::types::DbInstance;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType, Edge, EdgeType};
use crate::scope::AccountTarget;

pub struct DatabaseCollector;

pub fn map_db_instance(
    db: &DbInstance,
    account_id: &str,
    region: &str,
) -> (CanonicalResource, Option<Edge>) {
    let id = db.db_instance_identifier().unwrap_or_default();
    let arn = db.db_instance_arn().unwrap_or(id);
    let r = resource(
        CanonicalType::RelationalDb,
        arn,
        id,
        account_id,
        region,
        serde_json::json!({
            "engine": db.engine().unwrap_or_default(),
            "engine_version": db.engine_version().unwrap_or_default(),
            "multi_az": db.multi_az().unwrap_or(false),
            "instance_class": db.db_instance_class().unwrap_or_default(),
        }),
    );
    let edge = db
        .db_subnet_group()
        .and_then(|g| g.vpc_id())
        .map(|vpc| Edge {
            from_native_id: vpc.into(),
            to_native_id: arn.into(),
            edge_type: EdgeType::Contains,
        });
    (r, edge)
}

pub fn map_table(
    name: &str,
    arn: Option<&str>,
    account_id: &str,
    region: &str,
) -> CanonicalResource {
    let native_id = arn
        .map(str::to_owned)
        .unwrap_or_else(|| format!("arn:aws:dynamodb:{region}:{account_id}:table/{name}"));
    resource(
        CanonicalType::NoSqlDb,
        native_id,
        name,
        account_id,
        region,
        serde_json::json!({"engine": "dynamodb"}),
    )
}

#[async_trait::async_trait]
impl Collector for DatabaseCollector {
    fn name(&self) -> &'static str {
        "database"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        let rds = clients.rds();
        let mut pages = rds.describe_db_instances().into_paginator().items().send();
        while let Some(item) = pages.next().await {
            let db = item.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;
            let (r, edge) = map_db_instance(&db, &account.account_id, region);
            out.resources.push(r);
            out.edges.extend(edge);
        }

        let ddb = clients.dynamodb();
        let mut table_pages = ddb.list_tables().into_paginator().items().send();
        while let Some(item) = table_pages.next().await {
            let name = item.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;
            // describe for the ARN; tolerate per-table failures
            let arn = match ddb.describe_table().table_name(&name).send().await {
                Ok(d) => d.table().and_then(|t| t.table_arn().map(str::to_owned)),
                Err(e) => {
                    tracing::warn!(table = %name, error = %e,
                        "describe_table failed; using synthetic ARN");
                    None
                }
            };
            out.resources.push(map_table(
                &name,
                arn.as_deref(),
                &account.account_id,
                region,
            ));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CanonicalType, EdgeType};

    #[test]
    fn db_instance_maps_with_vpc_edge() {
        let db = aws_sdk_rds::types::DbInstance::builder()
            .db_instance_identifier("orders")
            .db_instance_arn("arn:aws:rds:us-east-1:111111111111:db:orders")
            .engine("postgres")
            .engine_version("16.2")
            .multi_az(true)
            .db_subnet_group(
                aws_sdk_rds::types::DbSubnetGroup::builder()
                    .vpc_id("vpc-123")
                    .build(),
            )
            .build();
        let (r, edge) = map_db_instance(&db, "111111111111", "us-east-1");
        assert_eq!(r.canonical_type, CanonicalType::RelationalDb);
        assert_eq!(r.native_id, "arn:aws:rds:us-east-1:111111111111:db:orders");
        assert_eq!(r.properties["engine"], "postgres");
        assert_eq!(r.properties["multi_az"], true);
        let edge = edge.unwrap();
        assert_eq!(edge.from_native_id, "vpc-123");
        assert_eq!(edge.edge_type, EdgeType::Contains);
    }

    #[test]
    fn dynamo_table_maps_to_nosql() {
        let r = map_table(
            "orders-events",
            Some("arn:aws:dynamodb:us-east-1:111111111111:table/orders-events"),
            "111111111111",
            "us-east-1",
        );
        assert_eq!(r.canonical_type, CanonicalType::NoSqlDb);
        assert_eq!(
            r.native_id,
            "arn:aws:dynamodb:us-east-1:111111111111:table/orders-events"
        );
    }

    #[test]
    fn dynamo_table_without_arn_uses_synthetic_id() {
        let r = map_table("t", None, "111111111111", "us-east-1");
        assert_eq!(
            r.native_id,
            "arn:aws:dynamodb:us-east-1:111111111111:table/t"
        );
    }
}
