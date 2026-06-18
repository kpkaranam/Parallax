use aws_sdk_sqs::error::ProvideErrorMetadata as _;

use crate::discovery::collectors::resource;
use crate::discovery::{
    classify_sdk_error, AwsClients, Collector, CollectorError, CollectorOutput,
};
use crate::model::{CanonicalResource, CanonicalType};
use crate::scope::AccountTarget;

pub struct MessagingCollector;

pub fn map_queue(
    url: &str,
    arn: Option<&str>,
    account_id: &str,
    region: &str,
) -> CanonicalResource {
    let native_id = arn.unwrap_or(url);
    let name = url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(url);
    resource(
        CanonicalType::MessageQueue,
        native_id,
        name,
        account_id,
        region,
        serde_json::json!({"kind": "queue"}),
    )
}

pub fn map_topic(arn: &str, account_id: &str, region: &str) -> CanonicalResource {
    let name = arn.rsplit(':').next().unwrap_or(arn);
    resource(
        CanonicalType::MessageQueue,
        arn,
        name,
        account_id,
        region,
        serde_json::json!({"kind": "topic"}),
    )
}

#[async_trait::async_trait]
impl Collector for MessagingCollector {
    fn name(&self) -> &'static str {
        "messaging"
    }

    async fn collect(
        &self,
        clients: &AwsClients,
        account: &AccountTarget,
        region: &str,
    ) -> Result<CollectorOutput, CollectorError> {
        let mut out = CollectorOutput::default();

        let sqs = clients.sqs();
        let mut queue_pages = sqs.list_queues().into_paginator().items().send();
        while let Some(item) = queue_pages.next().await {
            let url = item.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;
            let arn = match sqs
                .get_queue_attributes()
                .queue_url(&url)
                .attribute_names(aws_sdk_sqs::types::QueueAttributeName::QueueArn)
                .send()
                .await
            {
                Ok(a) => a
                    .attributes()
                    .and_then(|m| m.get(&aws_sdk_sqs::types::QueueAttributeName::QueueArn))
                    .map(|s| s.to_owned()),
                Err(e) => {
                    tracing::warn!(queue_url = %url, error = %e,
                        "get_queue_attributes failed; falling back to url as native_id");
                    None
                }
            };
            out.resources
                .push(map_queue(&url, arn.as_deref(), &account.account_id, region));
        }

        let sns = clients.sns();
        let mut topic_pages = sns.list_topics().into_paginator().items().send();
        while let Some(item) = topic_pages.next().await {
            let topic = item.map_err(|e| {
                classify_sdk_error(e.as_service_error().and_then(|s| s.code()), e.to_string())
            })?;
            if let Some(arn) = topic.topic_arn() {
                out.resources
                    .push(map_topic(arn, &account.account_id, region));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CanonicalType;

    #[test]
    fn queue_maps_from_url_and_arn() {
        let r = map_queue(
            "https://sqs.us-east-1.amazonaws.com/111111111111/orders-q",
            Some("arn:aws:sqs:us-east-1:111111111111:orders-q"),
            "111111111111",
            "us-east-1",
        );
        assert_eq!(r.canonical_type, CanonicalType::MessageQueue);
        assert_eq!(r.native_id, "arn:aws:sqs:us-east-1:111111111111:orders-q");
        assert_eq!(r.name, "orders-q");
        assert_eq!(r.properties["kind"], "queue");
    }

    #[test]
    fn queue_without_arn_falls_back_to_url() {
        let url = "http://localhost:4566/000000000000/local-q";
        let r = map_queue(url, None, "111111111111", "us-east-1");
        assert_eq!(r.native_id, url);
        assert_eq!(r.name, "local-q");
    }

    #[test]
    fn fifo_queue_name_preserves_suffix() {
        let r = map_queue(
            "https://sqs.us-east-1.amazonaws.com/111111111111/orders-q.fifo",
            Some("arn:aws:sqs:us-east-1:111111111111:orders-q.fifo"),
            "111111111111",
            "us-east-1",
        );
        assert_eq!(r.name, "orders-q.fifo");
    }

    #[test]
    fn trailing_slash_url_falls_back_to_full_url() {
        let url = "https://sqs.us-east-1.amazonaws.com/111111111111/q/";
        let r = map_queue(url, None, "111111111111", "us-east-1");
        assert_eq!(r.name, url);
    }

    #[test]
    fn topic_maps_from_arn() {
        let r = map_topic(
            "arn:aws:sns:us-east-1:111111111111:order-events",
            "111111111111",
            "us-east-1",
        );
        assert_eq!(r.canonical_type, CanonicalType::MessageQueue);
        assert_eq!(r.name, "order-events");
        assert_eq!(r.properties["kind"], "topic");
    }
}
