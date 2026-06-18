use async_trait::async_trait;
use base64::Engine as _;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs1v15::SigningKey;
use rsa::pkcs8::DecodePrivateKey;
use rsa::signature::{SignatureEncoding, Signer};
use rsa::RsaPrivateKey;
use sha2::{Digest, Sha256};

use crate::discovery::CollectorError;

/// Minimal OCI access (Resource Search + Identity + targeted detail GETs). A trait
/// so the provider/resolver can be tested against a fake (no network, no signing).
#[async_trait]
pub trait OciApi: Send + Sync {
    /// All resources in a compartment via Resource Search, following opc-next-page.
    async fn search_resources(
        &self,
        compartment_id: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError>;
    /// Compartment OCIDs under a root (tenancy/compartment OCID), incl. the root and subtree.
    async fn list_compartments(&self, root: &str) -> Result<Vec<String>, CollectorError>;
    /// vcnId for a subnet OCID (Core GetSubnet), if present.
    async fn get_subnet_vcn(&self, subnet_ocid: &str) -> Result<Option<String>, CollectorError>;
    /// kmsKeyId for an edge-bearing resource OCID, if present.
    async fn get_kms_key_id(
        &self,
        resource_type: &str,
        ocid: &str,
    ) -> Result<Option<String>, CollectorError>;
    /// kmsKeyId for an Object Storage bucket (by name; namespace resolved internally), if any.
    async fn get_bucket_kms_key(&self, bucket_name: &str)
        -> Result<Option<String>, CollectorError>;
    /// The primary VNIC's subnet OCID for an instance (ListVnicAttachments→GetVnic), if any.
    async fn get_instance_subnet(
        &self,
        compartment_id: &str,
        instance_ocid: &str,
    ) -> Result<Option<String>, CollectorError>;
    /// multi_az for a relational/cache resource (AutonomousDatabase Data Guard /
    /// RedisCluster replica nodes), via a detail GET. None if not applicable.
    async fn get_resource_multi_az(
        &self,
        resource_type: &str,
        ocid: &str,
    ) -> Result<Option<bool>, CollectorError>;
}

/// Builds the OCI `Signature` header for a set of ordered signed headers.
pub trait RequestSigner: Send + Sync {
    fn authorization(&self, signed: &[(&str, String)]) -> String;
}

/// RSA-SHA256 PKCS#1 v1.5 over the OCI signing string. Shared by both signers.
fn build_authorization(
    key_id: &str,
    signing_key: &SigningKey<Sha256>,
    signed: &[(&str, String)],
) -> String {
    let signing_string = signed
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let sig = signing_key.sign(signing_string.as_bytes());
    let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig.to_vec());
    let headers = signed.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(" ");
    format!(
        "Signature version=\"1\",keyId=\"{key_id}\",algorithm=\"rsa-sha256\",headers=\"{headers}\",signature=\"{sig_b64}\""
    )
}

/// Parsed ~/.oci/config plus the loaded private key, used to sign requests.
pub struct OciSigner {
    key_id: String, // "<tenancy>/<user>/<fingerprint>"
    signing_key: SigningKey<Sha256>,
}

impl OciSigner {
    /// keyId and an RSA-SHA256 PKCS#1 v1.5 signer over the OCI signing string.
    pub fn new(
        tenancy: &str,
        user: &str,
        fingerprint: &str,
        key_pem: &str,
    ) -> Result<Self, String> {
        let private_key = RsaPrivateKey::from_pkcs1_pem(key_pem)
            .or_else(|_| RsaPrivateKey::from_pkcs8_pem(key_pem))
            .map_err(|e| format!("invalid OCI private key: {e}"))?;
        Ok(Self {
            key_id: format!("{tenancy}/{user}/{fingerprint}"),
            signing_key: SigningKey::<Sha256>::new(private_key),
        })
    }
}

impl RequestSigner for OciSigner {
    /// Build the `Signature` header value for a request. `signed` is the ordered list
    /// of (header-name-lowercase, value) pairs that make up the signing string.
    fn authorization(&self, signed: &[(&str, String)]) -> String {
        build_authorization(&self.key_id, &self.signing_key, signed)
    }
}

/// Instance-principal signer: signs with a session key, keyId is `ST$<security-token>`.
pub struct InstancePrincipalSigner {
    session_key: SigningKey<Sha256>,
    key_id: String, // "ST$<security-token>"
}

impl RequestSigner for InstancePrincipalSigner {
    fn authorization(&self, signed: &[(&str, String)]) -> String {
        build_authorization(&self.key_id, &self.session_key, signed)
    }
}

/// Extract the tenancy OCID from an OCI instance leaf-cert subject string,
/// which carries an `OU=opc-tenant:<tenancy_ocid>` component.
fn tenancy_from_cert_subject(subject: &str) -> Option<String> {
    subject.split([',', '/']).map(str::trim).find_map(|part| {
        let v = part.strip_prefix("OU=").unwrap_or(part);
        v.strip_prefix("opc-tenant:").map(|t| t.to_string())
    })
}

/// Colon-separated lowercase hex SHA-256 of the certificate DER (the federation keyId fingerprint).
fn cert_fingerprint(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Live OCI client: signs each request and talks to the regional endpoints.
pub struct OciClient {
    http: reqwest::Client,
    signer: Box<dyn RequestSigner>,
    region: String,
    namespace: tokio::sync::OnceCell<String>,
}

impl OciClient {
    /// Build from ~/.oci/config (or `OCI_CONFIG_FILE` / `OCI_CONFIG_PROFILE`).
    /// Returns an error string if config/key is unavailable (so OCI stays optional).
    pub fn from_config() -> Result<Self, String> {
        let path = std::env::var("OCI_CONFIG_FILE").unwrap_or_else(|_| {
            let home = std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .unwrap_or_default();
            format!("{home}/.oci/config")
        });
        let profile = std::env::var("OCI_CONFIG_PROFILE").unwrap_or_else(|_| "DEFAULT".into());
        let text = std::fs::read_to_string(&path).map_err(|e| format!("read {path}: {e}"))?;
        let cfg = parse_ini_section(&text, &profile)
            .ok_or_else(|| format!("profile [{profile}] not found in {path}"))?;
        let get = |k: &str| {
            cfg.get(k)
                .cloned()
                .ok_or_else(|| format!("missing {k} in OCI config"))
        };
        let key_file = get("key_file")?;
        let key_file = shellexpand_home(&key_file);
        let key_pem =
            std::fs::read_to_string(&key_file).map_err(|e| format!("read key {key_file}: {e}"))?;
        let signer = OciSigner::new(
            &get("tenancy")?,
            &get("user")?,
            &get("fingerprint")?,
            &key_pem,
        )?;
        Ok(Self {
            http: reqwest::Client::new(),
            signer: Box::new(signer),
            region: get("region")?,
            namespace: tokio::sync::OnceCell::new(),
        })
    }

    /// Build from instance-principal auth (IMDS leaf cert + X.509 federation).
    /// Only works on an OCI compute instance; returns an error string otherwise.
    ///
    /// NOTE: the IMDS/federation HTTP path is offline-untested and validated only on an
    /// OCI compute instance. The pure pieces (tenancy parse, fingerprint, session signing)
    /// are unit-tested.
    pub async fn from_instance_principal() -> Result<Self, String> {
        use rsa::pkcs8::EncodePublicKey;

        let http = reqwest::Client::new();
        let imds = |p: &str| {
            let http = http.clone();
            let url = format!("http://169.254.169.254/opc/v2/{p}");
            async move {
                http.get(&url)
                    .header("Authorization", "Bearer Oracle")
                    .send()
                    .await
                    .map_err(|e| e.to_string())?
                    .text()
                    .await
                    .map_err(|e| e.to_string())
            }
        };
        let cert_pem = imds("identity/cert.pem").await?;
        let key_pem = imds("identity/key.pem").await?;
        let inter_pem = imds("identity/intermediate.pem").await?;
        let region = match std::env::var("PARALLAX_OCI_REGION") {
            Ok(r) if !r.is_empty() => r,
            _ => {
                // /opc/v2/instance/ returns JSON with a `region` field
                let inst = imds("instance/").await?;
                serde_json::from_str::<serde_json::Value>(&inst)
                    .ok()
                    .and_then(|v| v.get("region").and_then(|r| r.as_str()).map(String::from))
                    .ok_or("could not determine OCI region from IMDS")?
            }
        };

        // Parse leaf cert: tenancy from subject, DER for fingerprint + federation body.
        let (_, leaf_pem) =
            x509_parser::pem::parse_x509_pem(cert_pem.as_bytes()).map_err(|e| e.to_string())?;
        let leaf = leaf_pem.parse_x509().map_err(|e| e.to_string())?;
        let tenancy = tenancy_from_cert_subject(&leaf.subject().to_string())
            .ok_or("no opc-tenant OU in instance cert")?;
        let leaf_der_b64 = base64::engine::general_purpose::STANDARD.encode(&leaf_pem.contents);
        let fed_key_id = format!(
            "{tenancy}/fed-x509/{}",
            cert_fingerprint(&leaf_pem.contents)
        );

        let (_, inter_pem_parsed) =
            x509_parser::pem::parse_x509_pem(inter_pem.as_bytes()).map_err(|e| e.to_string())?;
        let inter_der_b64 =
            base64::engine::general_purpose::STANDARD.encode(&inter_pem_parsed.contents);

        let leaf_key = RsaPrivateKey::from_pkcs1_pem(&key_pem)
            .or_else(|_| RsaPrivateKey::from_pkcs8_pem(&key_pem))
            .map_err(|e| e.to_string())?;
        let leaf_signer = OciSigner {
            key_id: fed_key_id,
            signing_key: SigningKey::<Sha256>::new(leaf_key),
        };

        // Session keypair; its public key (DER, b64) is what the token is bound to.
        let session_priv =
            RsaPrivateKey::new(&mut rsa::rand_core::OsRng, 2048).map_err(|e| e.to_string())?;
        let session_pub_der = rsa::RsaPublicKey::from(&session_priv)
            .to_public_key_der()
            .map_err(|e| e.to_string())?;
        let session_pub_b64 =
            base64::engine::general_purpose::STANDARD.encode(session_pub_der.as_bytes());

        // Federate (signed POST with the LEAF key).
        let host = format!("auth.{region}.oraclecloud.com");
        let path = "/v1/x509";
        let body = serde_json::json!({
            "certificate": leaf_der_b64,
            "publicKey": session_pub_b64,
            "intermediateCertificates": [inter_der_b64],
        });
        let raw = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        let sha = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(&raw));
        let date = Self::now_rfc1123();
        let signed = vec![
            ("date", date.clone()),
            ("(request-target)", format!("post {path}")),
            ("host", host.clone()),
            ("content-length", raw.len().to_string()),
            ("content-type", "application/json".to_string()),
            ("x-content-sha256", sha.clone()),
        ];
        let auth = leaf_signer.authorization(&signed);
        let resp = http
            .post(format!("https://{host}{path}"))
            .header("date", date)
            .header("content-type", "application/json")
            .header("content-length", raw.len())
            .header("x-content-sha256", sha)
            .header("authorization", auth)
            .body(raw)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let text = resp.text().await.map_err(|e| e.to_string())?;
        let token = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("token").and_then(|t| t.as_str()).map(String::from))
            .ok_or_else(|| format!("federation response missing token: {text}"))?;

        let signer = InstancePrincipalSigner {
            session_key: SigningKey::<Sha256>::new(session_priv),
            key_id: format!("ST${token}"),
        };
        Ok(Self {
            http,
            signer: Box::new(signer),
            region,
            namespace: tokio::sync::OnceCell::new(),
        })
    }

    /// The region read from `~/.oci/config`; passed to the provider for resource stamping.
    pub fn region(&self) -> &str {
        &self.region
    }

    fn now_rfc1123() -> String {
        chrono::Utc::now()
            .format("%a, %d %b %Y %H:%M:%S GMT")
            .to_string()
    }

    async fn signed_get(
        &self,
        host: &str,
        path_and_query: &str,
    ) -> Result<serde_json::Value, CollectorError> {
        let date = Self::now_rfc1123();
        let signed = vec![
            ("(request-target)", format!("get {path_and_query}")),
            ("host", host.to_string()),
            ("date", date.clone()),
        ];
        let auth = self.signer.authorization(&signed);
        let resp = self
            .http
            .get(format!("https://{host}{path_and_query}"))
            .header("date", date)
            .header("authorization", auth)
            .send()
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))?;
        read_json(resp).await.map(|(v, _)| v)
    }

    async fn signed_get_paged(
        &self,
        host: &str,
        base_path_and_query: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let pq = match &page {
                Some(p) => format!("{base_path_and_query}&page={p}"),
                None => base_path_and_query.to_string(),
            };
            let date = Self::now_rfc1123();
            let signed = vec![
                ("(request-target)", format!("get {pq}")),
                ("host", host.to_string()),
                ("date", date.clone()),
            ];
            let auth = self.signer.authorization(&signed);
            let resp = self
                .http
                .get(format!("https://{host}{pq}"))
                .header("date", date)
                .header("authorization", auth)
                .send()
                .await
                .map_err(|e| CollectorError::Service(e.to_string()))?;
            let next = resp
                .headers()
                .get("opc-next-page")
                .and_then(|h| h.to_str().ok())
                .map(String::from);
            let (v, _) = read_json(resp).await?;
            if let Some(arr) = v.as_array() {
                out.extend(arr.iter().cloned());
            } else if let Some(arr) = v.get("items").and_then(|i| i.as_array()) {
                out.extend(arr.iter().cloned());
            }
            match next {
                Some(p) if !p.is_empty() => page = Some(p),
                _ => break,
            }
        }
        Ok(out)
    }

    async fn signed_post(
        &self,
        host: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<reqwest::Response, CollectorError> {
        let raw = serde_json::to_vec(body).map_err(|e| CollectorError::Service(e.to_string()))?;
        let sha = base64::engine::general_purpose::STANDARD.encode(Sha256::digest(&raw));
        let date = Self::now_rfc1123();
        let signed = vec![
            ("date", date.clone()),
            ("(request-target)", format!("post {path}")),
            ("host", host.to_string()),
            ("content-length", raw.len().to_string()),
            ("content-type", "application/json".to_string()),
            ("x-content-sha256", sha.clone()),
        ];
        let auth = self.signer.authorization(&signed);
        self.http
            .post(format!("https://{host}{path}"))
            .header("date", date)
            .header("content-type", "application/json")
            .header("content-length", raw.len())
            .header("x-content-sha256", sha)
            .header("authorization", auth)
            .body(raw)
            .send()
            .await
            .map_err(|e| CollectorError::Service(e.to_string()))
    }

    /// The Object Storage namespace for this tenancy (cached after first fetch).
    async fn object_storage_namespace(&self) -> Result<String, CollectorError> {
        self.namespace
            .get_or_try_init(|| async {
                let host = format!("objectstorage.{}.oraclecloud.com", self.region);
                let v = self.signed_get(&host, "/n").await?;
                v.as_str().map(String::from).ok_or_else(|| {
                    CollectorError::Service("namespace response not a string".into())
                })
            })
            .await
            .cloned()
    }
}

async fn read_json(
    resp: reqwest::Response,
) -> Result<(serde_json::Value, Vec<(String, String)>), CollectorError> {
    let status = resp.status();
    let body = resp
        .text()
        .await
        .map_err(|e| CollectorError::Service(e.to_string()))?;
    if !status.is_success() {
        let msg = format!("{status}: {body}");
        return Err(match status.as_u16() {
            401 | 403 => CollectorError::AccessDenied(msg),
            429 => CollectorError::Throttled(msg),
            _ => CollectorError::Service(msg),
        });
    }
    let v = serde_json::from_str(&body).map_err(|e| CollectorError::Service(e.to_string()))?;
    Ok((v, Vec::new()))
}

/// Parse a single `[section]` of a minimal INI file into key→value.
fn parse_ini_section(
    text: &str,
    section: &str,
) -> Option<std::collections::HashMap<String, String>> {
    let mut current = String::new();
    let mut map = std::collections::HashMap::new();
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            current = name.trim().to_string();
            if current == section {
                found = true;
            }
            continue;
        }
        if current == section {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    if found {
        Some(map)
    } else {
        None
    }
}

fn shellexpand_home(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        format!("{home}/{rest}")
    } else {
        path.to_string()
    }
}

/// Whether an OCI relational/cache resource is redundant, from its full detail JSON.
/// AutonomousDatabase → a local Data Guard standby; RedisCluster → replica nodes.
fn oci_multi_az(resource_type: &str, detail: &serde_json::Value) -> Option<bool> {
    match resource_type {
        "AutonomousDatabase" => detail.get("isDataGuardEnabled").and_then(|v| v.as_bool()),
        "RedisCluster" => detail
            .get("nodeCount")
            .and_then(|v| v.as_i64())
            .map(|n| n > 1),
        _ => None,
    }
}

#[async_trait]
impl OciApi for OciClient {
    async fn search_resources(
        &self,
        compartment_id: &str,
    ) -> Result<Vec<serde_json::Value>, CollectorError> {
        let host = format!("query.{}.oraclecloud.com", self.region);
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let path = match &page {
                Some(p) => format!("/20180409/resources/actions/search?limit=1000&page={p}"),
                None => "/20180409/resources/actions/search?limit=1000".to_string(),
            };
            let body = serde_json::json!({
                "type": "Structured",
                "query": format!("query all resources where compartmentId = '{compartment_id}'"),
            });
            let resp = self.signed_post(&host, &path, &body).await?;
            let next = resp
                .headers()
                .get("opc-next-page")
                .and_then(|h| h.to_str().ok())
                .map(String::from);
            let (v, _) = read_json(resp).await?;
            if let Some(items) = v.get("items").and_then(|i| i.as_array()) {
                out.extend(items.iter().cloned());
            }
            match next {
                Some(p) if !p.is_empty() => page = Some(p),
                _ => break,
            }
        }
        Ok(out)
    }

    async fn list_compartments(&self, root: &str) -> Result<Vec<String>, CollectorError> {
        let host = format!("identity.{}.oraclecloud.com", self.region);
        let path = format!(
            "/20160918/compartments?compartmentId={root}&compartmentIdInSubtree=true&accessLevel=ANY&limit=1000"
        );
        let items = self.signed_get_paged(&host, &path).await?;
        let mut ids: Vec<String> = items
            .iter()
            .filter_map(|c| c.get("id").and_then(|s| s.as_str()).map(String::from))
            .collect();
        // Include the root itself so resources directly under it are covered.
        if !ids.iter().any(|id| id == root) {
            ids.push(root.to_string());
        }
        Ok(ids)
    }

    async fn get_subnet_vcn(&self, subnet_ocid: &str) -> Result<Option<String>, CollectorError> {
        let host = format!("iaas.{}.oraclecloud.com", self.region);
        let v = self
            .signed_get(&host, &format!("/20160918/subnets/{subnet_ocid}"))
            .await?;
        Ok(v.get("vcnId").and_then(|s| s.as_str()).map(String::from))
    }

    async fn get_kms_key_id(
        &self,
        resource_type: &str,
        ocid: &str,
    ) -> Result<Option<String>, CollectorError> {
        // Edge-bearing types with a clean OCID GET exposing kmsKeyId.
        let (host, path) = match resource_type {
            "Database" | "AutonomousDatabase" | "DbSystem" => (
                format!("database.{}.oraclecloud.com", self.region),
                format!("/20160918/databases/{ocid}"),
            ),
            "BootVolume" | "Volume" | "BlockVolume" => (
                format!("iaas.{}.oraclecloud.com", self.region),
                format!("/20160918/volumes/{ocid}"),
            ),
            _ => return Ok(None),
        };
        let v = self.signed_get(&host, &path).await?;
        Ok(v.get("kmsKeyId").and_then(|s| s.as_str()).map(String::from))
    }

    async fn get_bucket_kms_key(
        &self,
        bucket_name: &str,
    ) -> Result<Option<String>, CollectorError> {
        let ns = self.object_storage_namespace().await?;
        let host = format!("objectstorage.{}.oraclecloud.com", self.region);
        let path = format!("/n/{ns}/b/{bucket_name}");
        let v = self.signed_get(&host, &path).await?;
        Ok(v.get("kmsKeyId").and_then(|s| s.as_str()).map(String::from))
    }

    async fn get_instance_subnet(
        &self,
        compartment_id: &str,
        instance_ocid: &str,
    ) -> Result<Option<String>, CollectorError> {
        let host = format!("iaas.{}.oraclecloud.com", self.region);
        let atts = self
            .signed_get(
                &host,
                &format!(
                    "/20160918/vnicAttachments?compartmentId={compartment_id}&instanceId={instance_ocid}"
                ),
            )
            .await?;
        let vnic_id = atts.as_array().and_then(|a| {
            a.iter()
                .find_map(|att| att.get("vnicId").and_then(|v| v.as_str()))
        });
        let Some(vnic_id) = vnic_id else {
            return Ok(None);
        };
        let vnic = self
            .signed_get(&host, &format!("/20160918/vnics/{vnic_id}"))
            .await?;
        Ok(vnic
            .get("subnetId")
            .and_then(|s| s.as_str())
            .map(String::from))
    }

    async fn get_resource_multi_az(
        &self,
        resource_type: &str,
        ocid: &str,
    ) -> Result<Option<bool>, CollectorError> {
        let (host, path) = match resource_type {
            "AutonomousDatabase" => (
                format!("database.{}.oraclecloud.com", self.region),
                format!("/20160918/autonomousDatabases/{ocid}"),
            ),
            "RedisCluster" => (
                format!("redis.{}.oci.oraclecloud.com", self.region),
                format!("/20220315/redisClusters/{ocid}"),
            ),
            _ => return Ok(None),
        };
        let v = self.signed_get(&host, &path).await?;
        Ok(oci_multi_az(resource_type, &v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::pkcs1v15::VerifyingKey;
    use rsa::signature::Verifier;
    use rsa::RsaPublicKey;

    // A small deterministic key generated at test time (no network, no fixtures).
    fn test_signer() -> (OciSigner, RsaPublicKey) {
        let mut rng = rsa::rand_core::OsRng;
        let private = RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let public = RsaPublicKey::from(&private);
        let signer = OciSigner {
            key_id: "ten/usr/fp".into(),
            signing_key: SigningKey::<Sha256>::new(private),
        };
        (signer, public)
    }

    #[test]
    fn authorization_header_has_expected_shape_and_verifies() {
        let (signer, public) = test_signer();
        let signed = vec![
            ("(request-target)", "get /20160918/compartments".to_string()),
            ("host", "identity.us-ashburn-1.oraclecloud.com".to_string()),
            ("date", "Mon, 16 Jun 2026 00:00:00 GMT".to_string()),
        ];
        let auth = signer.authorization(&signed);
        assert!(auth.starts_with("Signature version=\"1\","));
        assert!(auth.contains("keyId=\"ten/usr/fp\""));
        assert!(auth.contains("algorithm=\"rsa-sha256\""));
        assert!(auth.contains("headers=\"(request-target) host date\""));

        // The signature in the header must verify over the reconstructed signing string.
        let sig_b64 = auth
            .split("signature=\"")
            .nth(1)
            .unwrap()
            .trim_end_matches('"');
        let sig_bytes = base64::engine::general_purpose::STANDARD
            .decode(sig_b64)
            .unwrap();
        let signing_string = "(request-target): get /20160918/compartments\nhost: identity.us-ashburn-1.oraclecloud.com\ndate: Mon, 16 Jun 2026 00:00:00 GMT";
        let vk = VerifyingKey::<Sha256>::new(public);
        let sig = rsa::pkcs1v15::Signature::try_from(sig_bytes.as_slice()).unwrap();
        vk.verify(signing_string.as_bytes(), &sig)
            .expect("signature verifies");
    }

    #[test]
    fn parses_tenancy_from_subject() {
        let s = "CN=ocid1.instance.oc1..aaa, OU=opc-tenant:ocid1.tenancy.oc1..ten, O=Oracle";
        assert_eq!(
            tenancy_from_cert_subject(s).as_deref(),
            Some("ocid1.tenancy.oc1..ten")
        );
        assert_eq!(tenancy_from_cert_subject("CN=x, O=y"), None);
    }

    #[test]
    fn instance_principal_signer_signs_and_verifies() {
        use rsa::pkcs1v15::{Signature, VerifyingKey};
        use rsa::signature::Verifier;
        use rsa::RsaPublicKey;
        let mut rng = rsa::rand_core::OsRng;
        let private = RsaPrivateKey::new(&mut rng, 2048).unwrap();
        let public = RsaPublicKey::from(&private);
        let signer = InstancePrincipalSigner {
            session_key: SigningKey::<Sha256>::new(private),
            key_id: "ST$abc.def.ghi".into(),
        };
        let signed = vec![
            ("(request-target)", "get /20180409/resources".to_string()),
            ("host", "query.us-ashburn-1.oraclecloud.com".to_string()),
            ("date", "Mon, 16 Jun 2026 00:00:00 GMT".to_string()),
        ];
        let auth = signer.authorization(&signed);
        assert!(auth.contains("keyId=\"ST$abc.def.ghi\""));
        let sig_b64 = auth
            .split("signature=\"")
            .nth(1)
            .unwrap()
            .trim_end_matches('"');
        let sig = Signature::try_from(
            base64::engine::general_purpose::STANDARD
                .decode(sig_b64)
                .unwrap()
                .as_slice(),
        )
        .unwrap();
        let signing_string = "(request-target): get /20180409/resources\nhost: query.us-ashburn-1.oraclecloud.com\ndate: Mon, 16 Jun 2026 00:00:00 GMT";
        VerifyingKey::<Sha256>::new(public)
            .verify(signing_string.as_bytes(), &sig)
            .expect("verifies");
    }

    #[test]
    fn oci_multi_az_matrix() {
        assert_eq!(
            oci_multi_az(
                "AutonomousDatabase",
                &serde_json::json!({"isDataGuardEnabled": true})
            ),
            Some(true)
        );
        assert_eq!(
            oci_multi_az(
                "AutonomousDatabase",
                &serde_json::json!({"isDataGuardEnabled": false})
            ),
            Some(false)
        );
        assert_eq!(
            oci_multi_az("RedisCluster", &serde_json::json!({"nodeCount": 3})),
            Some(true)
        );
        assert_eq!(
            oci_multi_az("RedisCluster", &serde_json::json!({"nodeCount": 1})),
            Some(false)
        );
        assert_eq!(
            oci_multi_az("DbSystem", &serde_json::json!({"nodeCount": 2})),
            None
        );
    }

    #[test]
    fn parses_ini_default_profile() {
        let ini = "[DEFAULT]\nuser=ocid1.user\nfingerprint=aa:bb\ntenancy=ocid1.tenancy\nregion=us-ashburn-1\nkey_file=~/.oci/key.pem\n";
        let m = parse_ini_section(ini, "DEFAULT").unwrap();
        assert_eq!(m.get("region").unwrap(), "us-ashburn-1");
        assert_eq!(m.get("tenancy").unwrap(), "ocid1.tenancy");
        assert!(parse_ini_section(ini, "NOPE").is_none());
    }
}
