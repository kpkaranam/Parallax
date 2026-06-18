#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub bind_addr: String,
    pub neo4j_uri: String,
    pub neo4j_user: String,
    pub neo4j_password: String,
    pub floci_endpoint: String,
    /// GCP root scope for discovery (e.g. `projects/my-proj` or `organizations/123`).
    /// `None` means GCP is disabled. Set via `PARALLAX_GCP_SCOPE`; absent or empty ⇒ `None`.
    pub gcp_scope: Option<String>,
    /// Azure root scope for discovery (e.g. `subscriptions/<id>` or `managementGroups/<id>`).
    /// `None` means Azure is disabled. Set via `PARALLAX_AZURE_SCOPE`; absent or empty ⇒ `None`.
    pub azure_scope: Option<String>,
    /// OCI root scope for discovery (tenancy or compartment OCID).
    /// `None` means OCI is disabled. Set via `PARALLAX_OCI_SCOPE`; absent or empty ⇒ `None`.
    pub oci_scope: Option<String>,
    /// OCI auth mode: `instance_principal` (IMDS + X.509 federation) or the default
    /// API-key signing from `~/.oci/config`. Set via `PARALLAX_OCI_AUTH`.
    pub oci_auth: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        // Treat set-but-empty env vars as absent so defaults still apply.
        let get = |key: &str, default: &str| {
            lookup(key)
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.into())
        };
        let get_opt = |key: &str| lookup(key).filter(|v| !v.is_empty());
        Self {
            bind_addr: get("BIND_ADDR", "0.0.0.0:8080"),
            neo4j_uri: get("NEO4J_URI", "bolt://127.0.0.1:7687"),
            neo4j_user: get("NEO4J_USER", "neo4j"),
            neo4j_password: get("NEO4J_PASSWORD", "parallax-dev"),
            floci_endpoint: get("FLOCI_ENDPOINT", "http://localhost:4566"),
            gcp_scope: get_opt("PARALLAX_GCP_SCOPE"),
            azure_scope: get_opt("PARALLAX_AZURE_SCOPE"),
            oci_scope: get_opt("PARALLAX_OCI_SCOPE"),
            oci_auth: get_opt("PARALLAX_OCI_AUTH"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_apply_when_env_absent() {
        let cfg = Config::from_lookup(|_| None);
        assert_eq!(cfg.bind_addr, "0.0.0.0:8080");
        assert_eq!(cfg.neo4j_uri, "bolt://127.0.0.1:7687");
        assert_eq!(cfg.neo4j_user, "neo4j");
        assert_eq!(cfg.neo4j_password, "parallax-dev");
        assert_eq!(cfg.floci_endpoint, "http://localhost:4566");
        assert_eq!(cfg.gcp_scope, None);
        assert_eq!(cfg.azure_scope, None);
        assert_eq!(cfg.oci_scope, None);
        assert_eq!(cfg.oci_auth, None);
    }

    #[test]
    fn env_overrides_defaults() {
        let cfg = Config::from_lookup(|k| match k {
            "NEO4J_URI" => Some("bolt://neo4j:7687".into()),
            "BIND_ADDR" => Some("0.0.0.0:9999".into()),
            _ => None,
        });
        assert_eq!(cfg.neo4j_uri, "bolt://neo4j:7687");
        assert_eq!(cfg.bind_addr, "0.0.0.0:9999");
        assert_eq!(cfg.neo4j_user, "neo4j");
        assert_eq!(cfg.neo4j_password, "parallax-dev");
        assert_eq!(cfg.gcp_scope, None);
        assert_eq!(cfg.azure_scope, None);
        assert_eq!(cfg.oci_scope, None);
        assert_eq!(cfg.oci_auth, None);
    }

    #[test]
    fn empty_env_values_fall_back_to_defaults() {
        let cfg = Config::from_lookup(|_| Some(String::new()));
        assert_eq!(cfg, Config::from_lookup(|_| None));
    }

    #[test]
    fn gcp_scope_set_from_env() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_GCP_SCOPE" => Some("organizations/123".into()),
            _ => None,
        });
        assert_eq!(cfg.gcp_scope, Some("organizations/123".into()));
    }

    #[test]
    fn gcp_scope_empty_env_yields_none() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_GCP_SCOPE" => Some(String::new()),
            _ => None,
        });
        assert_eq!(cfg.gcp_scope, None);
    }

    #[test]
    fn azure_scope_set_from_env() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_AZURE_SCOPE" => Some("subscriptions/abc".into()),
            _ => None,
        });
        assert_eq!(cfg.azure_scope, Some("subscriptions/abc".into()));
    }

    #[test]
    fn azure_scope_empty_env_yields_none() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_AZURE_SCOPE" => Some(String::new()),
            _ => None,
        });
        assert_eq!(cfg.azure_scope, None);
    }

    #[test]
    fn oci_scope_set_from_env() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_OCI_SCOPE" => Some("ocid1.tenancy.oc1..aaaa".into()),
            _ => None,
        });
        assert_eq!(cfg.oci_scope, Some("ocid1.tenancy.oc1..aaaa".into()));
    }

    #[test]
    fn oci_scope_empty_env_yields_none() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_OCI_SCOPE" => Some(String::new()),
            _ => None,
        });
        assert_eq!(cfg.oci_scope, None);
        assert_eq!(cfg.oci_auth, None);
    }

    #[test]
    fn oci_auth_set_from_env() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_OCI_AUTH" => Some("instance_principal".into()),
            _ => None,
        });
        assert_eq!(cfg.oci_auth, Some("instance_principal".into()));
    }

    #[test]
    fn oci_auth_empty_env_yields_none() {
        let cfg = Config::from_lookup(|k| match k {
            "PARALLAX_OCI_AUTH" => Some(String::new()),
            _ => None,
        });
        assert_eq!(cfg.oci_auth, None);
    }
}
