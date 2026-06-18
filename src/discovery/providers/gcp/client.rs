use async_trait::async_trait;

use crate::discovery::CollectorError;

/// Minimal Cloud Asset Inventory + Resource Manager access. A trait so the
/// provider/resolver can be tested against a fake (no network).
#[async_trait]
pub trait GcpApi: Send + Sync {
    /// All resource assets in a scope (e.g. "projects/{id}") as raw JSON objects
    /// from Cloud Asset Inventory `searchAllResources`, following pagination.
    async fn search_all_resources(
        &self,
        scope: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError>;

    /// Project ids under a scope ("organizations/{id}" | "folders/{id}" | "projects/{id}")
    /// via Cloud Resource Manager. A single "projects/{id}" returns just that project.
    async fn list_projects(&self, scope: &str) -> Result<Vec<String>, CollectorError>;

    /// Full resource data for specific asset types via CAI `listAssets`
    /// (`contentType=RESOURCE`). Each item has `name`, `assetType`, and
    /// `resource.data` (the full resource JSON). Following pagination.
    async fn list_resource_data(
        &self,
        scope: &str,
        asset_types: &[&str],
    ) -> Result<Vec<serde_json::Value>, CollectorError>;
}

/// Live implementation over REST with an ADC bearer token.
pub struct GcpClient {
    http: reqwest::Client,
    auth: std::sync::Arc<dyn gcp_auth::TokenProvider>,
}

impl GcpClient {
    /// Build from Application Default Credentials. Returns an error string if no
    /// credentials are available (so callers can make GCP optional).
    pub async fn from_adc() -> Result<Self, String> {
        let auth = gcp_auth::provider().await.map_err(|e| e.to_string())?;
        Ok(Self {
            http: reqwest::Client::new(),
            auth,
        })
    }

    async fn token(&self) -> Result<String, CollectorError> {
        let scopes = &["https://www.googleapis.com/auth/cloud-platform.read-only"];
        let t = self
            .auth
            .token(scopes)
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))?;
        Ok(t.as_str().to_string())
    }

    async fn get_json(&self, url: &str) -> Result<serde_json::Value, CollectorError> {
        let token = self.token().await?;
        let resp = self
            .http
            .get(url)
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

#[async_trait]
impl GcpApi for GcpClient {
    async fn search_all_resources(
        &self,
        scope: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError> {
        let mut out = Vec::new();
        let mut page_token = String::new();
        loop {
            let mut url = format!(
                "https://cloudasset.googleapis.com/v1/{scope}:searchAllResources?assetTypes=*&pageSize=500"
            );
            if !page_token.is_empty() {
                url.push_str(&format!("&pageToken={page_token}"));
            }
            let v = self.get_json(&url).await?;
            if let Some(items) = v.get("results").and_then(|r| r.as_array()) {
                out.extend(items.iter().cloned());
            }
            match v.get("nextPageToken").and_then(|t| t.as_str()) {
                Some(t) if !t.is_empty() => page_token = t.to_string(),
                _ => break,
            }
        }
        Ok(out)
    }

    async fn list_projects(&self, scope: &str) -> Result<Vec<String>, CollectorError> {
        if let Some(pid) = scope.strip_prefix("projects/") {
            return Ok(vec![pid.to_string()]);
        }
        // Resource Manager v3 projects:search with a parent filter.
        let url = format!(
            "https://cloudresourcemanager.googleapis.com/v3/projects:search?query=parent:{scope}"
        );
        let v = self.get_json(&url).await?;
        let ids = v
            .get("projects")
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|p| {
                        p.get("projectId")
                            .and_then(|s| s.as_str())
                            .map(String::from)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(ids)
    }

    async fn list_resource_data(
        &self,
        scope: &str,
        asset_types: &[&str],
    ) -> Result<Vec<serde_json::Value>, CollectorError> {
        let types: String = asset_types
            .iter()
            .map(|t| format!("&assetTypes={t}"))
            .collect();
        let mut out = Vec::new();
        let mut page_token = String::new();
        loop {
            let mut url = format!(
                "https://cloudasset.googleapis.com/v1/{scope}/assets?contentType=RESOURCE&pageSize=500{types}"
            );
            if !page_token.is_empty() {
                url.push_str(&format!("&pageToken={page_token}"));
            }
            let v = self.get_json(&url).await?;
            if let Some(items) = v.get("assets").and_then(|a| a.as_array()) {
                out.extend(items.iter().cloned());
            }
            match v.get("nextPageToken").and_then(|t| t.as_str()) {
                Some(t) if !t.is_empty() => page_token = t.to_string(),
                _ => break,
            }
        }
        Ok(out)
    }
}
