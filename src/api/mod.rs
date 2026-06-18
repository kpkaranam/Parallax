use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{routing::get, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::discovery::{Collector, DiscoveryEngine, DiscoveryReport, DiscoveryScope};
use crate::graph::GraphStore;
use crate::materialize::floci::FlociProvider;
use crate::materialize::plan::build_plan;
use crate::materialize::{EmulatorProvider, Materializer, Support};
use crate::model::{CanonicalType, GraphSnapshot, OrgNode, OrgNodeKind};
use crate::scope::{AccountTarget, ScopeResolver};
use crate::simulation::blast_radius::BlastRadius;
use crate::simulation::{Simulation, SimulationInput};

const DEFAULT_BACKEND_TIMEOUT: Duration = Duration::from_secs(10);

pub type CollectorFactory = Arc<dyn Fn() -> Vec<Box<dyn Collector>> + Send + Sync>;

pub struct ProviderEntry {
    pub provider: Arc<dyn crate::discovery::provider::CloudProvider>,
    pub scope_resolver: Option<Arc<dyn ScopeResolver>>,
}

pub type ProviderRegistry = std::collections::HashMap<String, ProviderEntry>;

fn default_registry() -> ProviderRegistry {
    let mut m = std::collections::HashMap::new();
    m.insert(
        "aws".to_string(),
        ProviderEntry {
            provider: Arc::new(crate::discovery::providers::aws::AwsProvider::default_aws()),
            scope_resolver: None,
        },
    );
    m
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RunState {
    Running { started_at: String },
    Completed { report: DiscoveryReport },
    Failed { error: String },
}

pub struct ApiOptions {
    pub store: Arc<dyn GraphStore>,
    pub backend_timeout: Duration,
    pub providers: ProviderRegistry,
    pub floci_endpoint: String,
    pub archive: Option<Arc<dyn crate::graph::archive::SnapshotArchive>>,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Arc<dyn GraphStore>,
    pub backend_timeout: Duration,
    pub providers: Arc<ProviderRegistry>,
    pub runs: Arc<RwLock<HashMap<String, RunState>>>,
    pub floci_endpoint: String,
    pub archive: Option<Arc<dyn crate::graph::archive::SnapshotArchive>>,
}

pub fn app(store: Arc<dyn GraphStore>) -> Router {
    app_with_options(ApiOptions {
        store,
        backend_timeout: DEFAULT_BACKEND_TIMEOUT,
        providers: default_registry(),
        floci_endpoint: "http://localhost:4566".into(),
        archive: None,
    })
}

pub fn app_with_timeout(store: Arc<dyn GraphStore>, backend_timeout: Duration) -> Router {
    app_with_options(ApiOptions {
        store,
        backend_timeout,
        providers: default_registry(),
        floci_endpoint: "http://localhost:4566".into(),
        archive: None,
    })
}

pub fn app_with_options(opts: ApiOptions) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api/graph", get(get_graph))
        .route("/api/discover", axum::routing::post(post_discover))
        .route("/api/discoveries/{run_id}", get(get_discovery))
        .route("/api/snapshots", get(get_snapshots))
        .route("/api/snapshots/diff", get(get_snapshot_diff))
        .route("/api/snapshots/{id}/resources", get(get_snapshot_resources))
        .route("/api/simulate", axum::routing::post(post_simulate))
        .route("/api/materialize", axum::routing::post(post_materialize))
        .route("/api/sandbox/seed", axum::routing::post(post_sandbox_seed))
        .route("/api/emulator/status", get(get_emulator_status))
        .route("/api/canonical-types", get(get_canonical_types))
        .with_state(AppState {
            store: opts.store,
            backend_timeout: opts.backend_timeout,
            providers: Arc::new(opts.providers),
            runs: Arc::new(RwLock::new(HashMap::new())),
            floci_endpoint: opts.floci_endpoint,
            archive: opts.archive,
        })
}

async fn health() -> Json<serde_json::Value> {
    Json(json!({"status": "ok"}))
}

async fn get_canonical_types() -> Json<serde_json::Value> {
    let types: Vec<serde_json::Value> = CanonicalType::ALL
        .iter()
        .map(|ct| {
            let m = ct.meta();
            json!({
                "id": m.id,
                "display_name": m.display_name,
                "category": serde_json::to_value(m.category).unwrap(),
                "description": m.description,
            })
        })
        .collect();
    Json(json!({ "types": types }))
}

async fn get_graph(
    State(state): State<AppState>,
) -> Result<Json<GraphSnapshot>, (StatusCode, String)> {
    match tokio::time::timeout(state.backend_timeout, state.store.get_graph()).await {
        Err(_) => {
            tracing::error!(timeout = ?state.backend_timeout, "get_graph timed out");
            Err((
                StatusCode::SERVICE_UNAVAILABLE,
                "graph backend unavailable (timed out) — is Neo4j running?".to_string(),
            ))
        }
        Ok(Err(e)) => {
            tracing::error!(error = %e, "get_graph failed");
            Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
        }
        Ok(Ok(g)) => Ok(Json(g)),
    }
}

#[derive(Deserialize)]
struct DiscoverRequest {
    /// Provider to use ("aws" by default). Unknown provider → 400.
    provider: Option<String>,
    /// Explicit accounts; if omitted, the configured ScopeResolver is used.
    accounts: Option<Vec<AccountTarget>>,
    region: Option<String>,
    endpoint_url: Option<String>,
}

async fn post_discover(
    State(state): State<AppState>,
    Json(req): Json<DiscoverRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), (StatusCode, String)> {
    let provider_id = req.provider.as_deref().unwrap_or("aws");
    let Some(entry) = state.providers.get(provider_id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("unknown provider '{provider_id}'"),
        ));
    };

    // (accounts, org_nodes, total_discovered, capped) — the cap is never silent: the
    // response always reports the true scope size alongside what's included.
    let (accounts, org_nodes, total_discovered, capped) =
        match (req.accounts, &entry.scope_resolver) {
            (Some(a), _) if !a.is_empty() => {
                let n = a.len();
                // Explicit-accounts mode: synthesize one CloudAccount OrgNode per account
                // (parent None) so account containment edges work without a resolver.
                let synth_nodes: Vec<OrgNode> = a
                    .iter()
                    .map(|acct| OrgNode {
                        kind: OrgNodeKind::CloudAccount,
                        native_id: acct.account_id.clone(),
                        name: acct.name.clone(),
                        parent_native_id: None,
                    })
                    .collect();
                (a, synth_nodes, n, false)
            }
            (_, Some(resolver)) => {
                let res = resolver
                    .resolve()
                    .await
                    .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
                (
                    res.accounts,
                    res.org_nodes,
                    res.total_discovered,
                    res.capped,
                )
            }
            _ => {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "no accounts provided and no scope resolver configured".into(),
                ))
            }
        };
    let accounts_included = accounts.len();
    let scope = DiscoveryScope {
        accounts,
        region: req.region.unwrap_or_else(|| "us-east-1".into()),
        endpoint_url: req.endpoint_url,
        org_nodes,
    };
    let run_id = uuid::Uuid::new_v4().to_string();

    // Insert running state — release the lock before spawning.
    {
        state.runs.write().unwrap().insert(
            run_id.clone(),
            RunState::Running {
                started_at: chrono::Utc::now().to_rfc3339(),
            },
        );
    }

    let engine = match &state.archive {
        Some(a) => DiscoveryEngine::with_archive(state.store.clone(), a.clone()),
        None => DiscoveryEngine::new(state.store.clone()),
    };
    let provider = entry.provider.clone();
    let runs = state.runs.clone();
    let id = run_id.clone();
    tokio::spawn(async move {
        let result = engine.run(&scope, &*provider).await;
        // Acquire the lock only to write the final state; do not hold it across await.
        let mut guard = runs.write().unwrap();
        match result {
            Ok(report) => {
                guard.insert(id, RunState::Completed { report });
            }
            Err(e) => {
                guard.insert(
                    id,
                    RunState::Failed {
                        error: e.to_string(),
                    },
                );
            }
        }
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "run_id": run_id,
            "accounts_included": accounts_included,
            "total_discovered": total_discovered,
            "capped": capped,
        })),
    ))
}

async fn get_discovery(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<RunState>, (StatusCode, String)> {
    state
        .runs
        .read()
        .unwrap()
        .get(&run_id)
        .cloned()
        .map(Json)
        .ok_or((StatusCode::NOT_FOUND, "unknown discovery run".into()))
}

async fn post_simulate(
    State(state): State<AppState>,
    Json(input): Json<SimulationInput>,
) -> Result<Json<crate::simulation::SimulationResult>, (StatusCode, String)> {
    let sim = BlastRadius::new(state.store.clone());
    match tokio::time::timeout(state.backend_timeout, sim.run(&input)).await {
        Err(_) => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "graph backend unavailable (timed out)".into(),
        )),
        Ok(Ok(result)) => Ok(Json(result)),
        Ok(Err(e)) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn get_snapshots(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    if let Some(archive) = &state.archive {
        let rows = archive
            .list_snapshots()
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let snapshots: Vec<_> = rows
            .iter()
            .map(|s| {
                json!({
                    "snapshot_id": s.snapshot_id,
                    "resources": s.resources,
                    "active": s.resources,
                    "discovered_at": s.discovered_at,
                })
            })
            .collect();
        return Ok(Json(json!({
            "snapshots": snapshots,
            "retention": {"max": crate::graph::archive::max_snapshots()},
        })));
    }

    // v1: derive snapshot listing from the graph (distinct snapshot_id + counts).
    let g = tokio::time::timeout(state.backend_timeout, state.store.get_graph())
        .await
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "graph backend unavailable".into(),
            )
        })?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Aggregate per snapshot_id: (total, active, discovered_at). discovered_at is
    // uniform per snapshot (set once at end of collection); keep the max defensively.
    let mut acc: std::collections::BTreeMap<String, (usize, usize, String)> = Default::default();
    for n in &g.nodes {
        let entry = acc.entry(n.snapshot_id.clone()).or_default();
        entry.0 += 1;
        if n.state == crate::model::ResourceState::Active {
            entry.1 += 1;
        }
        if n.discovered_at > entry.2 {
            entry.2.clone_from(&n.discovered_at);
        }
    }
    // Order chronologically, newest first (rfc3339 sorts lexicographically by time);
    // tie-break by resource count so the listing is deterministic.
    let mut rows: Vec<(String, usize, usize, String)> = acc
        .into_iter()
        .map(|(id, (total, active, ts))| (id, total, active, ts))
        .collect();
    rows.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.cmp(&b.0))
    });
    let snapshots: Vec<_> = rows
        .into_iter()
        .map(|(id, total, active, ts)| {
            json!({"snapshot_id": id, "resources": total, "active": active, "discovered_at": ts})
        })
        .collect();
    Ok(Json(json!({ "snapshots": snapshots })))
}

#[derive(Deserialize, Default)]
struct MaterializeRequest {
    #[serde(default = "default_true")]
    dry_run: bool,
    /// Optional: only materialize resources in these accounts (else whole graph).
    #[serde(default)]
    account_ids: Vec<String>,
}

fn default_true() -> bool {
    true
}

async fn post_materialize(
    State(state): State<AppState>,
    body: Option<Json<MaterializeRequest>>,
) -> Result<Json<crate::materialize::MaterializationReport>, (StatusCode, String)> {
    let req = body.map(|Json(b)| b).unwrap_or_default();
    let snap = tokio::time::timeout(state.backend_timeout, state.store.get_graph())
        .await
        .map_err(|_| {
            (
                StatusCode::SERVICE_UNAVAILABLE,
                "graph backend unavailable".into(),
            )
        })?
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let mut resources = snap.nodes;
    if !req.account_ids.is_empty() {
        resources.retain(|r| req.account_ids.contains(&r.account_id));
    }
    let provider = FlociProvider::new(state.floci_endpoint.clone(), "us-east-1");
    let plan = build_plan(&resources, &snap.edges, &provider);
    let report = Materializer::new()
        .apply(&plan, &snap.edges, &provider, req.dry_run)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(report))
}

async fn post_sandbox_seed(
    State(state): State<AppState>,
) -> Result<Json<crate::materialize::sandbox::SandboxReport>, (StatusCode, String)> {
    let provider = FlociProvider::new(state.floci_endpoint.clone(), "us-east-1");
    crate::materialize::sandbox::seed_sandbox(state.store.clone(), &provider, true)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))
}

async fn get_snapshot_resources(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::graph::archive::SnapshotContents>, (StatusCode, String)> {
    let Some(archive) = &state.archive else {
        return Err((
            StatusCode::NOT_IMPLEMENTED,
            "snapshot archive not configured".into(),
        ));
    };
    match archive.get_snapshot_resources(&id).await {
        Ok(Some(c)) => Ok(Json(c)),
        Ok(None) => Err((StatusCode::NOT_FOUND, format!("snapshot {id} not found"))),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

#[derive(serde::Deserialize)]
struct DiffQuery {
    from: Option<String>,
    to: Option<String>,
}

async fn get_snapshot_diff(
    State(state): State<AppState>,
    axum::extract::Query(q): axum::extract::Query<DiffQuery>,
) -> Result<Json<crate::graph::archive::SnapshotDiff>, (StatusCode, String)> {
    let Some(archive) = &state.archive else {
        return Err((
            StatusCode::NOT_IMPLEMENTED,
            "snapshot archive not configured".into(),
        ));
    };
    let (Some(from), Some(to)) = (q.from, q.to) else {
        return Err((
            StatusCode::BAD_REQUEST,
            "from and to query params are required".into(),
        ));
    };
    match archive.diff(&from, &to).await {
        Ok(Some(d)) => Ok(Json(d)),
        Ok(None) => Err((StatusCode::NOT_FOUND, "unknown snapshot id".into())),
        Err(e) => Err((StatusCode::INTERNAL_SERVER_ERROR, e.to_string())),
    }
}

async fn get_emulator_status(State(state): State<AppState>) -> Json<serde_json::Value> {
    let provider = FlociProvider::new(state.floci_endpoint.clone(), "us-east-1");
    let reachable = provider.ensure_running().await.is_ok();
    let mut support = serde_json::Map::new();
    for ct in CanonicalType::ALL {
        let s = match provider.supports(ct) {
            Support::Full => "full",
            Support::Approximate => "approximate",
            Support::Unsupported => "unsupported",
        };
        // serialize the canonical type as its snake_case tag
        let key = serde_json::to_value(ct)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string();
        support.insert(key, serde_json::Value::String(s.into()));
    }
    Json(json!({
        "endpoint": state.floci_endpoint,
        "reachable": reachable,
        "support": support,
    }))
}
