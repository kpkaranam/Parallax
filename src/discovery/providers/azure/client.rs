use async_trait::async_trait;

use crate::discovery::CollectorError;

const ARG_URL: &str =
    "https://management.azure.com/providers/Microsoft.ResourceGraph/resources?api-version=2021-03-01";

/// Minimal Azure Resource Graph + subscription enumeration. A trait so the
/// provider/resolver can be tested against a fake (no network).
#[async_trait]
pub trait AzureApi: Send + Sync {
    /// All resources in a subscription via Azure Resource Graph, following `$skipToken`.
    async fn query_resources(
        &self,
        subscription_id: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError>;

    /// Subscription ids under a scope: `subscriptions/{id}` returns just that one;
    /// `managementGroups/{id}` enumerates descendant subscriptions; empty ⇒ all accessible.
    async fn list_subscriptions(&self, scope: &str) -> Result<Vec<String>, CollectorError>;
}

/// Live implementation over REST with a default Azure credential bearer token.
pub struct AzureClient {
    http: reqwest::Client,
    cred: std::sync::Arc<dyn azure_core::credentials::TokenCredential>,
}

impl AzureClient {
    /// Build a credential covering both dev and prod. Returns an error string if
    /// no credential can be constructed (so callers can make Azure optional).
    ///
    /// azure_identity 1.0.0 removed the combined `DefaultAzureCredential`, so we
    /// compose the equivalent: workload identity (AKS federated token) or managed
    /// identity (App Service / VM MSI) when running in Azure, else developer tools
    /// (`az login`) for local dev. Each `new(None)` reads its config from the
    /// environment and returns `Result<Arc<_>>` (all impl `TokenCredential`).
    pub async fn from_default() -> Result<Self, String> {
        use azure_core::credentials::TokenCredential;
        let cred: std::sync::Arc<dyn TokenCredential> =
            if std::env::var("AZURE_FEDERATED_TOKEN_FILE").is_ok() {
                azure_identity::WorkloadIdentityCredential::new(None).map_err(|e| e.to_string())?
            } else if std::env::var("IDENTITY_ENDPOINT").is_ok()
                || std::env::var("MSI_ENDPOINT").is_ok()
            {
                azure_identity::ManagedIdentityCredential::new(None).map_err(|e| e.to_string())?
            } else {
                azure_identity::DeveloperToolsCredential::new(None).map_err(|e| e.to_string())?
            };
        Ok(Self {
            http: reqwest::Client::new(),
            cred,
        })
    }

    async fn token(&self) -> Result<String, CollectorError> {
        let scopes = &["https://management.azure.com/.default"];
        let t = self
            .cred
            .get_token(scopes, None)
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))?;
        Ok(t.token.secret().to_string())
    }

    async fn send(
        &self,
        req: reqwest::RequestBuilder,
    ) -> Result<serde_json::Value, CollectorError> {
        let token = self.token().await?;
        let resp = req
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))?;
        let status = resp.status();
        let body = resp
            .text()
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))?;
        if !status.is_success() {
            let msg = format!("{status}: {body}");
            return Err(if status.as_u16() == 403 {
                CollectorError::AccessDenied(msg)
            } else if status.as_u16() == 429 {
                CollectorError::Throttled(msg)
            } else {
                CollectorError::Service(msg)
            });
        }
        serde_json::from_str(&body).map_err(|e| CollectorError::Service(e.to_string()))
    }
}

fn subscription_ids_from_arg(v: &serde_json::Value) -> Vec<String> {
    v.get("data")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|row| {
                    row.get("subscriptionId")
                        .and_then(|s| s.as_str())
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default()
}

#[async_trait]
impl AzureApi for AzureClient {
    async fn query_resources(
        &self,
        subscription_id: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError> {
        let mut out = Vec::new();
        let mut skip_token: Option<String> = None;
        loop {
            let mut options = serde_json::json!({ "$top": 1000 });
            if let Some(t) = &skip_token {
                options["$skipToken"] = serde_json::Value::String(t.clone());
            }
            let body = serde_json::json!({
                "subscriptions": [subscription_id],
                "query": "Resources | project id, name, type, location, resourceGroup, subscriptionId, identity, properties, zones",
                "options": options,
            });
            let v = self.send(self.http.post(ARG_URL).json(&body)).await?;
            if let Some(items) = v.get("data").and_then(|d| d.as_array()) {
                out.extend(items.iter().cloned());
            }
            match v.get("$skipToken").and_then(|t| t.as_str()) {
                Some(t) if !t.is_empty() => skip_token = Some(t.to_string()),
                _ => break,
            }
        }
        Ok(out)
    }

    async fn list_subscriptions(&self, scope: &str) -> Result<Vec<String>, CollectorError> {
        if let Some(sid) = scope.strip_prefix("subscriptions/") {
            return Ok(vec![sid.to_string()]);
        }
        if let Some(mg) = scope.strip_prefix("managementGroups/") {
            let body = serde_json::json!({
                "managementGroups": [mg],
                "query": "ResourceContainers | where type =~ 'microsoft.resources/subscriptions' | project subscriptionId",
            });
            let v = self.send(self.http.post(ARG_URL).json(&body)).await?;
            return Ok(subscription_ids_from_arg(&v));
        }
        // empty / unset ⇒ all accessible subscriptions via ARM
        let url = "https://management.azure.com/subscriptions?api-version=2020-01-01";
        let v = self.send(self.http.get(url)).await?;
        let ids = v
            .get("value")
            .and_then(|a| a.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        s.get("subscriptionId")
                            .and_then(|x| x.as_str())
                            .map(String::from)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ids)
    }
}
