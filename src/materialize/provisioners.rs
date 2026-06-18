use aws_sdk_dynamodb::types::{
    AttributeDefinition, BillingMode, KeySchemaElement, KeyType, ScalarAttributeType,
};

use crate::discovery::AwsClients;
use crate::materialize::EmulatorError;
use crate::model::{CanonicalResource, CanonicalType};

fn err(e: impl std::fmt::Display) -> EmulatorError {
    EmulatorError::Provision(e.to_string())
}

fn subtype(r: &CanonicalResource) -> &str {
    r.properties
        .get("subtype")
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

/// Provision one resource; returns its new emulator id. `parent_new_id` is the
/// freshly-created CONTAINS parent's id (e.g. a new vpc id), when applicable.
pub async fn provision(
    r: &CanonicalResource,
    parent_new_id: Option<&str>,
    clients: &AwsClients,
) -> Result<String, EmulatorError> {
    match r.canonical_type {
        CanonicalType::ObjectStorage => {
            clients
                .s3()
                .create_bucket()
                .bucket(&r.name)
                .send()
                .await
                .map_err(err)?;
            Ok(r.name.clone())
        }
        CanonicalType::MessageQueue => {
            let kind = r
                .properties
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("queue");
            if kind == "topic" {
                let out = clients
                    .sns()
                    .create_topic()
                    .name(&r.name)
                    .send()
                    .await
                    .map_err(err)?;
                Ok(out.topic_arn().unwrap_or(&r.name).to_string())
            } else {
                let out = clients
                    .sqs()
                    .create_queue()
                    .queue_name(&r.name)
                    .send()
                    .await
                    .map_err(err)?;
                Ok(out.queue_url().unwrap_or(&r.name).to_string())
            }
        }
        CanonicalType::NoSqlDb => {
            let attr_def = AttributeDefinition::builder()
                .attribute_name("id")
                .attribute_type(ScalarAttributeType::S)
                .build()
                .map_err(err)?;
            let key_schema = KeySchemaElement::builder()
                .attribute_name("id")
                .key_type(KeyType::Hash)
                .build()
                .map_err(err)?;
            let out = clients
                .dynamodb()
                .create_table()
                .table_name(&r.name)
                .attribute_definitions(attr_def)
                .key_schema(key_schema)
                .billing_mode(BillingMode::PayPerRequest)
                .send()
                .await
                .map_err(err)?;
            Ok(out
                .table_description()
                .and_then(|d| d.table_arn())
                .unwrap_or(&r.name)
                .to_string())
        }
        CanonicalType::VirtualNetwork => provision_network(r, parent_new_id, clients).await,
        CanonicalType::RelationalDb => {
            let engine = r
                .properties
                .get("engine")
                .and_then(|v| v.as_str())
                .unwrap_or("postgres");
            clients
                .rds()
                .create_db_instance()
                .db_instance_identifier(&r.name)
                .engine(engine)
                .db_instance_class("db.t3.micro")
                .allocated_storage(20)
                .master_username("parallax")
                .master_user_password("parallax-sandbox-pw")
                .send()
                .await
                .map_err(err)?;
            Ok(r.name.clone())
        }
        other => Err(EmulatorError::Provision(format!(
            "{other:?} is not provisionable"
        ))),
    }
}

async fn provision_network(
    r: &CanonicalResource,
    parent_new_id: Option<&str>,
    clients: &AwsClients,
) -> Result<String, EmulatorError> {
    let ec2 = clients.ec2();
    match subtype(r) {
        "vpc" => {
            let cidr = r
                .properties
                .get("cidr_block")
                .and_then(|v| v.as_str())
                .unwrap_or("10.0.0.0/16");
            let out = ec2
                .create_vpc()
                .cidr_block(cidr)
                .send()
                .await
                .map_err(err)?;
            out.vpc()
                .and_then(|v| v.vpc_id())
                .map(|s| s.to_string())
                .ok_or_else(|| EmulatorError::Provision("create_vpc returned no id".into()))
        }
        "subnet" => {
            let vpc = parent_new_id.ok_or_else(|| {
                EmulatorError::Provision("subnet has no provisioned VPC parent".into())
            })?;
            let cidr = r
                .properties
                .get("cidr_block")
                .and_then(|v| v.as_str())
                .unwrap_or("10.0.0.0/24");
            let out = ec2
                .create_subnet()
                .vpc_id(vpc)
                .cidr_block(cidr)
                .send()
                .await
                .map_err(err)?;
            out.subnet()
                .and_then(|s| s.subnet_id())
                .map(|s| s.to_string())
                .ok_or_else(|| EmulatorError::Provision("create_subnet returned no id".into()))
        }
        "security_group" => {
            let vpc = parent_new_id.ok_or_else(|| {
                EmulatorError::Provision("security group has no provisioned VPC parent".into())
            })?;
            let out = ec2
                .create_security_group()
                .vpc_id(vpc)
                .group_name(&r.name)
                .description("parallax materialized")
                .send()
                .await
                .map_err(err)?;
            out.group_id().map(|s| s.to_string()).ok_or_else(|| {
                EmulatorError::Provision("create_security_group returned no id".into())
            })
        }
        other => Err(EmulatorError::Provision(format!(
            "unknown VirtualNetwork subtype '{other}'"
        ))),
    }
}
