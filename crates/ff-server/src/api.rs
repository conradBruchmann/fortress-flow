use axum::{
    body::Bytes,
    extract::{
        ws::{CloseFrame, Message, WebSocket},
        Extension, Path, Query, State, WebSocketUpgrade,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use ff_core::{ApprovalDecision, ApprovalRegistry, NodeRegistry, RunEvent, Workflow};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;
use uuid::Uuid;

use crate::credentials::{redacted_summary, CredentialStore};
use crate::file_watcher::FileWatcher;
use crate::mail_poller::MailPoller;
use crate::runs::{self, RunRegistry};
use crate::scheduler::Scheduler;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub ollama: ff_ollama::OllamaClient,
    pub node_registry: Arc<NodeRegistry>,
    pub runs: RunRegistry,
    pub approvals: Arc<ApprovalRegistry>,
    pub credentials: Arc<CredentialStore>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/models", get(list_models))
        .route("/api/node-kinds", get(list_node_kinds))
        .route("/api/plan", post(plan_workflow))
        .route("/api/workflows", get(list_workflows).post(save_workflow))
        .route(
            "/api/workflows/{id}",
            get(get_workflow).delete(delete_workflow),
        )
        .route(
            "/api/credentials",
            get(list_credentials).post(save_credential),
        )
        .route(
            "/api/credentials/{name}",
            axum::routing::delete(delete_credential),
        )
        .route("/api/examples", get(crate::examples::list))
        .route("/api/examples/{slug}", get(crate::examples::get))
        .route("/api/runs", get(list_runs).post(create_run))
        .route("/api/runs/{id}", get(get_run))
        .route("/api/runs/{id}/cancel", post(cancel_run))
        .route("/api/runs/{id}/approve/{node_id}", post(submit_approval))
        .route("/hook/{workflow_id}/{token}", post(webhook_handler))
        .route("/ws/runs/{id}", get(ws_run))
        .with_state(state)
}

/// `GET /api/health` — liveness probe. Static 200 with the service name.
async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok", "service": "fortress-flow" }))
}

/// `GET /api/models` — forwards to Ollama's `/api/tags`, returns the list of
/// installed model names plus a suggested default (`qwen3-coder:30b` if
/// installed, else the first qwen3-coder, else the first model).
async fn list_models(State(state): State<AppState>) -> Response {
    match state.ollama.list_models().await {
        Ok(models) => {
            let names: Vec<String> = models.into_iter().map(|m| m.name).collect();
            let default = pick_default(&names);
            Json(json!({ "models": names, "default": default })).into_response()
        }
        Err(e) => {
            tracing::warn!(error = %e, "ollama list_models failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({
                    "error": e.to_string(),
                    "hint": "is `ollama serve` running on http://127.0.0.1:11434?"
                })),
            )
                .into_response()
        }
    }
}

/// `GET /api/node-kinds` — returns every `kind` the registry currently knows
/// about, along with its JSON schema, a palette category, and whether runs
/// of this node require user approval. Used by the visual editor to render
/// the node palette and the schema-driven config form.
async fn list_node_kinds(State(state): State<AppState>) -> impl IntoResponse {
    Json(json!({ "kinds": node_kind_descriptors(&state.node_registry) }))
}

/// Builds the ordered node-kind descriptor list from a `NodeRegistry`.
/// Pulled out of the handler so it's testable without an `AppState`.
pub(crate) fn node_kind_descriptors(registry: &ff_core::NodeRegistry) -> Vec<Value> {
    let empty_cfg = Value::Object(Default::default());
    let mut kinds: Vec<Value> = registry
        .kinds()
        .filter_map(|k| registry.get(k).map(|n| (k.to_string(), n)))
        .map(|(kind, node)| {
            json!({
                "kind": kind,
                "category": category_for(&kind),
                "schema": node.schema(),
                "requires_approval": node.requires_approval(&empty_cfg),
            })
        })
        .collect();
    kinds.sort_by(|a, b| {
        a.get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(b.get("kind").and_then(Value::as_str).unwrap_or(""))
    });
    kinds
}

/// Groups node kinds into palette categories for the visual editor.
/// Stable contract; extend alongside new node kinds.
pub(crate) fn category_for(kind: &str) -> &'static str {
    if kind.starts_with("trigger.") {
        return "trigger";
    }
    if kind.starts_with("llm.") {
        return "llm";
    }
    if kind.starts_with("vector.") {
        return "vector";
    }
    match kind {
        "shell.exec" => "shell",
        "http.request" | "transform" | "template" | "log" => "data",
        _ => "other",
    }
}

#[cfg(test)]
mod node_kinds_tests {
    use super::*;
    use async_trait::async_trait;
    use ff_core::{Node, NodeError, NodeRegistry, RunCtx};

    struct Fake {
        kind: &'static str,
        approval: bool,
    }
    #[async_trait]
    impl Node for Fake {
        fn kind(&self) -> &'static str {
            self.kind
        }
        fn schema(&self) -> Value {
            json!({"type":"object","title":self.kind,"properties":{}})
        }
        fn requires_approval(&self, _c: &Value) -> bool {
            self.approval
        }
        async fn execute(&self, _c: &Value, _i: Value, _x: &RunCtx) -> Result<Value, NodeError> {
            Ok(Value::Null)
        }
    }

    #[test]
    fn category_mapping_covers_every_kind_prefix() {
        assert_eq!(category_for("trigger.cron"), "trigger");
        assert_eq!(category_for("trigger.manual"), "trigger");
        assert_eq!(category_for("llm.call"), "llm");
        assert_eq!(category_for("vector.query"), "vector");
        assert_eq!(category_for("shell.exec"), "shell");
        assert_eq!(category_for("http.request"), "data");
        assert_eq!(category_for("transform"), "data");
        assert_eq!(category_for("template"), "data");
        assert_eq!(category_for("log"), "data");
        assert_eq!(category_for("future.unknown"), "other");
    }

    #[test]
    fn descriptor_list_is_sorted_and_complete() {
        let mut r = NodeRegistry::new();
        r.register(Fake {
            kind: "http.request",
            approval: false,
        });
        r.register(Fake {
            kind: "shell.exec",
            approval: true,
        });
        r.register(Fake {
            kind: "trigger.cron",
            approval: false,
        });

        let out = node_kind_descriptors(&r);
        let kinds: Vec<_> = out
            .iter()
            .map(|v| v["kind"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(kinds, vec!["http.request", "shell.exec", "trigger.cron"]);

        let shell = out.iter().find(|v| v["kind"] == "shell.exec").unwrap();
        assert_eq!(shell["category"], "shell");
        assert_eq!(shell["requires_approval"], true);
        assert!(shell["schema"].is_object());

        let http = out.iter().find(|v| v["kind"] == "http.request").unwrap();
        assert_eq!(http["category"], "data");
        assert_eq!(http["requires_approval"], false);
    }
}

fn pick_default(models: &[String]) -> Option<String> {
    const PREFERRED: &str = "qwen3-coder:30b";
    if models.iter().any(|m| m == PREFERRED) {
        return Some(PREFERRED.to_string());
    }
    models
        .iter()
        .find(|m| m.starts_with("qwen3-coder"))
        .cloned()
        .or_else(|| models.first().cloned())
}

// ─── Workflow CRUD ─────────────────────────────────────────────────────────

/// `GET /api/workflows` — list all saved workflows with their enabled flag
/// and any webhook URLs (extracted from `trigger.webhook` nodes). No DAG
/// body — call `/api/workflows/{id}` for that.
async fn list_workflows(State(state): State<AppState>) -> Response {
    type Row = (String, String, String, i64, String, String);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, name, dag_json, enabled, created_at, updated_at \
         FROM workflows ORDER BY updated_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let out: Vec<_> = rows
        .into_iter()
        .map(|(id, name, dag_json, enabled, created_at, updated_at)| {
            let webhooks = serde_json::from_str::<Workflow>(&dag_json)
                .ok()
                .map(|w| extract_webhooks(&w, &id))
                .unwrap_or_default();
            json!({
                "id": id,
                "name": name,
                "enabled": enabled != 0,
                "created_at": created_at,
                "updated_at": updated_at,
                "webhooks": webhooks,
            })
        })
        .collect();
    Json(json!({ "workflows": out })).into_response()
}

fn extract_webhooks(wf: &Workflow, workflow_id: &str) -> Vec<Value> {
    wf.nodes
        .iter()
        .filter(|n| n.kind == "trigger.webhook")
        .filter_map(|n| {
            let token = n.config.get("token").and_then(Value::as_str)?;
            Some(json!({
                "node_id": n.id,
                "path": format!("/hook/{workflow_id}/{token}"),
                "description": n.config.get("description").and_then(Value::as_str).unwrap_or(""),
                "signed": n.config.get("verify_signature").is_some(),
            }))
        })
        .collect()
}

/// `GET /api/workflows/{id}` — full DAG body + metadata for a single saved
/// workflow.
async fn get_workflow(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    type Row = (String, String, String, i64, String, String);
    let row: Option<Row> = sqlx::query_as(
        "SELECT id, name, dag_json, enabled, created_at, updated_at \
         FROM workflows WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    match row {
        Some((id, name, dag_json, enabled, created_at, updated_at)) => {
            let dag = serde_json::from_str::<Value>(&dag_json).unwrap_or(Value::Null);
            Json(json!({
                "id": id,
                "name": name,
                "workflow": dag,
                "enabled": enabled != 0,
                "created_at": created_at,
                "updated_at": updated_at,
            }))
            .into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "workflow not found" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SaveWorkflowReq {
    workflow: Workflow,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

/// `POST /api/workflows` — upsert a workflow by id. Triggers a re-sync of the
/// cron scheduler and the filesystem watcher so newly-enabled cron or
/// filewatch nodes fire immediately.
async fn save_workflow(
    State(state): State<AppState>,
    Extension(scheduler): Extension<Arc<Scheduler>>,
    Extension(file_watcher): Extension<Arc<FileWatcher>>,
    Extension(mail_poller): Extension<Arc<MailPoller>>,
    Json(req): Json<SaveWorkflowReq>,
) -> Response {
    let dag_json = match serde_json::to_string(&req.workflow) {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    };

    let res = sqlx::query(
        "INSERT INTO workflows (id, name, dag_json, enabled) VALUES (?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
            name = excluded.name, \
            dag_json = excluded.dag_json, \
            enabled = excluded.enabled, \
            updated_at = datetime('now')",
    )
    .bind(req.workflow.id.to_string())
    .bind(&req.workflow.name)
    .bind(&dag_json)
    .bind(i64::from(req.enabled))
    .execute(&state.db)
    .await;

    if let Err(e) = res {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }

    if let Err(e) = scheduler.sync(state.clone()).await {
        tracing::warn!(error = %e, "scheduler sync after save failed");
    }
    if let Err(e) = file_watcher.sync(state.clone()).await {
        tracing::warn!(error = %e, "file_watcher sync after save failed");
    }
    if let Err(e) = mail_poller.sync(state.clone()).await {
        tracing::warn!(error = %e, "mail_poller sync after save failed");
    }

    Json(json!({
        "id": req.workflow.id,
        "enabled": req.enabled,
    }))
    .into_response()
}

/// `DELETE /api/workflows/{id}` — removes the workflow. Foreign-key cascade
/// in the schema also deletes every `runs` row and every `run_events` row
/// belonging to it. Scheduler and file-watcher re-sync afterwards.
async fn delete_workflow(
    State(state): State<AppState>,
    Extension(scheduler): Extension<Arc<Scheduler>>,
    Extension(file_watcher): Extension<Arc<FileWatcher>>,
    Extension(mail_poller): Extension<Arc<MailPoller>>,
    Path(id): Path<Uuid>,
) -> Response {
    let res = sqlx::query("DELETE FROM workflows WHERE id = ?")
        .bind(id.to_string())
        .execute(&state.db)
        .await;

    if let Err(e) = res {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response();
    }
    if let Err(e) = scheduler.sync(state.clone()).await {
        tracing::warn!(error = %e, "scheduler sync after delete failed");
    }
    if let Err(e) = file_watcher.sync(state.clone()).await {
        tracing::warn!(error = %e, "file_watcher sync after delete failed");
    }
    if let Err(e) = mail_poller.sync(state.clone()).await {
        tracing::warn!(error = %e, "mail_poller sync after delete failed");
    }
    StatusCode::NO_CONTENT.into_response()
}

// ─── Webhook trigger ───────────────────────────────────────────────────────

/// `POST /hook/{workflow_id}/{token}` — external trigger entry point. Looks
/// up the workflow, verifies the token (constant-time compare), optionally
/// verifies HMAC against the raw body, then starts a run with the request
/// metadata (`{method, headers, body, fired_at}`) as the workflow input.
///
/// Returns 404 for unknown workflow or token mismatch, 403 if the workflow
/// is disabled, 401 if HMAC verification fails, 202 otherwise.
async fn webhook_handler(
    State(state): State<AppState>,
    Path((workflow_id, token)): Path<(Uuid, String)>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    type Row = (String, i64);
    let row: Option<Row> = sqlx::query_as("SELECT dag_json, enabled FROM workflows WHERE id = ?")
        .bind(workflow_id.to_string())
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);

    let Some((dag_json, enabled)) = row else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "workflow not found" })),
        )
            .into_response();
    };
    if enabled == 0 {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "workflow disabled" })),
        )
            .into_response();
    }
    let wf: Workflow = match serde_json::from_str(&dag_json) {
        Ok(w) => w,
        Err(e) => {
            tracing::error!(%workflow_id, error = %e, "corrupt workflow dag_json");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "corrupt workflow" })),
            )
                .into_response();
        }
    };

    let matched_node = wf.nodes.iter().find(|n| {
        n.kind == "trigger.webhook"
            && n.config
                .get("token")
                .and_then(Value::as_str)
                .map(|t| constant_time_eq(t.as_bytes(), token.as_bytes()))
                .unwrap_or(false)
    });
    let Some(matched_node) = matched_node else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no matching webhook trigger for this token" })),
        )
            .into_response();
    };

    // HMAC check (if configured) — against raw body bytes, BEFORE JSON parse.
    if let Some(verify_cfg) = matched_node.config.get("verify_signature") {
        if let Err(e) = verify_signature(verify_cfg, &headers, &body) {
            tracing::warn!(%workflow_id, node_id = %matched_node.id, error = %e, "webhook signature verification failed");
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": format!("signature verification failed: {e}") })),
            )
                .into_response();
        }
    }

    let body_value: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));

    let mut headers_map = serde_json::Map::new();
    for (k, v) in headers.iter() {
        if let Ok(s) = v.to_str() {
            headers_map.insert(k.to_string(), Value::String(s.to_string()));
        }
    }

    let input = json!({
        "method": "POST",
        "headers": Value::Object(headers_map),
        "body": body_value,
        "fired_at": ff_core::now_rfc3339(),
    });

    match runs::start_run(&state, wf, input, "webhook").await {
        Ok(run_id) => (StatusCode::ACCEPTED, Json(json!({ "run_id": run_id }))).into_response(),
        Err(e) => {
            tracing::error!(%workflow_id, error = %e, "webhook: start_run failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

/// HMAC-SHA256/SHA1 over the raw request payload — compares the computed
/// hex digest against the header value (prefix stripped first). Constant-time.
fn verify_signature(cfg: &Value, headers: &HeaderMap, body: &[u8]) -> Result<(), String> {
    let secret = cfg
        .get("secret")
        .and_then(Value::as_str)
        .ok_or("missing secret")?;
    let header_name = cfg
        .get("header")
        .and_then(Value::as_str)
        .ok_or("missing header")?;
    let algorithm = cfg
        .get("algorithm")
        .and_then(Value::as_str)
        .unwrap_or("sha256");
    let prefix = cfg.get("prefix").and_then(Value::as_str).unwrap_or("");

    let header_value = headers
        .get(header_name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| format!("missing header: {header_name}"))?;

    let received = header_value.strip_prefix(prefix).unwrap_or(header_value);

    let expected = match algorithm {
        "sha256" => compute_hmac_sha256(secret.as_bytes(), body),
        "sha1" => compute_hmac_sha1(secret.as_bytes(), body),
        other => return Err(format!("unsupported algorithm: {other}")),
    };

    if !constant_time_eq(expected.as_bytes(), received.as_bytes()) {
        return Err("signature mismatch".into());
    }
    Ok(())
}

fn compute_hmac_sha256(key: &[u8], data: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(data);
    hex_encode(&mac.finalize().into_bytes())
}

fn compute_hmac_sha1(key: &[u8], data: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    let mut mac = Hmac::<Sha1>::new_from_slice(key).expect("HMAC accepts any key size");
    mac.update(data);
    hex_encode(&mac.finalize().into_bytes())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Constant-time comparison so token length and content can't be inferred
/// via a timing attack. For local deployments more hygiene than necessity,
/// but it costs nothing.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// ─── Credentials CRUD ─────────────────────────────────────────────────────

/// `GET /api/credentials` — list credential profile metadata (id, name, kind,
/// timestamps). Never returns decrypted secret data.
async fn list_credentials(State(state): State<AppState>) -> Response {
    match state.credentials.list().await {
        Ok(items) => {
            let out: Vec<Value> = items.iter().map(redacted_summary).collect();
            Json(json!({ "credentials": out })).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SaveCredentialReq {
    name: String,
    kind: String,
    data: Value,
}

/// `POST /api/credentials` — upsert by name. Body is encrypted with the
/// locally-generated master key before touching disk.
async fn save_credential(
    State(state): State<AppState>,
    Json(req): Json<SaveCredentialReq>,
) -> Response {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "name must be non-empty" })),
        )
            .into_response();
    }
    match state
        .credentials
        .save(req.name.trim(), &req.kind, &req.data)
        .await
    {
        Ok(id) => {
            Json(json!({ "id": id, "name": req.name.trim(), "kind": req.kind })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

/// `DELETE /api/credentials/{name}` — remove a credential profile by name.
async fn delete_credential(State(state): State<AppState>, Path(name): Path<String>) -> Response {
    match state.credentials.delete(&name).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "credential not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

// ─── Planner ───────────────────────────────────────────────────────────────

/// `POST /api/plan` — runs the LLM planner (`ff_planner::plan`) and returns
/// a validated workflow plus an explanation. 502 on Ollama errors, 422 if
/// the planner gave up after 3 attempts.
async fn plan_workflow(
    State(state): State<AppState>,
    Json(req): Json<ff_planner::PlanRequest>,
) -> Response {
    match ff_planner::plan(&state.ollama, state.node_registry.clone(), req).await {
        Ok(resp) => Json(json!(resp)).into_response(),
        Err(e) => {
            tracing::warn!(error = %e, "planner failed");
            let status = match e {
                ff_planner::PlannerError::Ollama(_) => StatusCode::BAD_GATEWAY,
                ff_planner::PlannerError::GaveUp { .. } => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, Json(json!({ "error": e.to_string() }))).into_response()
        }
    }
}

// ─── Runs ──────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct CreateRunReq {
    workflow: Workflow,
    #[serde(default)]
    input: Value,
}

#[derive(Deserialize)]
struct ListRunsQuery {
    workflow_id: Option<String>,
    status: Option<String>,
    /// ISO-8601 timestamp — only runs started at or after this time.
    since: Option<String>,
    /// Max rows returned. Default 50, hard-capped at 500.
    limit: Option<u32>,
}

/// `GET /api/runs` — run history with optional filters: `workflow_id`,
/// `status`, `since` (ISO-8601), `limit` (default 50, capped at 500).
/// Essential for "why did my nightly workflow fail the last 3 nights?"
/// debugging.
async fn list_runs(State(state): State<AppState>, Query(q): Query<ListRunsQuery>) -> Response {
    let limit = q.limit.unwrap_or(50).min(500) as i64;

    let mut sql = String::from(
        "SELECT id, workflow_id, status, started_at, finished_at, trigger_kind \
         FROM runs WHERE 1=1",
    );
    let mut binds: Vec<String> = Vec::new();
    if let Some(wid) = &q.workflow_id {
        sql.push_str(" AND workflow_id = ?");
        binds.push(wid.clone());
    }
    if let Some(st) = &q.status {
        sql.push_str(" AND status = ?");
        binds.push(st.clone());
    }
    if let Some(ts) = &q.since {
        sql.push_str(" AND started_at >= ?");
        binds.push(ts.clone());
    }
    sql.push_str(" ORDER BY started_at DESC LIMIT ?");

    type Row = (String, String, String, String, Option<String>, String);
    let mut query = sqlx::query_as::<_, Row>(&sql);
    for b in &binds {
        query = query.bind(b);
    }
    query = query.bind(limit);

    let rows: Vec<Row> = query.fetch_all(&state.db).await.unwrap_or_default();

    let out: Vec<Value> = rows
        .into_iter()
        .map(
            |(id, workflow_id, status, started_at, finished_at, trigger_kind)| {
                json!({
                    "id": id,
                    "workflow_id": workflow_id,
                    "status": status,
                    "started_at": started_at,
                    "finished_at": finished_at,
                    "trigger_kind": trigger_kind,
                })
            },
        )
        .collect();

    Json(json!({ "runs": out, "count": out.len() })).into_response()
}

/// `POST /api/runs` — start a run with an inline workflow and input.
/// `trigger_kind` is recorded as `"manual"`; cron/webhook/filewatch use
/// their own entry points.
async fn create_run(State(state): State<AppState>, Json(req): Json<CreateRunReq>) -> Response {
    match runs::start_run(&state, req.workflow, req.input, "manual").await {
        Ok(run_id) => (StatusCode::ACCEPTED, Json(json!({ "run_id": run_id }))).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "start_run failed");
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response()
        }
    }
}

/// `GET /api/runs/{id}` — status + metadata for a single run. Prefers the
/// in-memory registry (live runs); falls back to the DB so historical runs
/// remain queryable after the server restarts.
async fn get_run(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    if let Some(h) = state.runs.get(id).await {
        let status = *h.status.read().await;
        let finished_at = h.finished_at.read().await.clone();
        return Json(json!({
            "run_id": h.run_id,
            "status": status,
            "started_at": h.started_at,
            "finished_at": finished_at,
            "workflow": h.workflow.as_ref(),
            "input": h.input,
        }))
        .into_response();
    }

    // DB fallback.
    type RunRow = (String, String, String, Option<String>, Option<String>);
    let row: Option<RunRow> = sqlx::query_as(
        "SELECT status, started_at, input_json, finished_at, output_json FROM runs WHERE id = ?",
    )
    .bind(id.to_string())
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    match row {
        Some((status, started, input, finished, output)) => Json(json!({
            "run_id": id,
            "status": status,
            "started_at": started,
            "finished_at": finished,
            "input": serde_json::from_str::<Value>(&input).unwrap_or(Value::Null),
            "output": output.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        }))
        .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "run not found" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct ApproveReq {
    decision: ApprovalDecision,
}

/// `POST /api/runs/{id}/approve/{node_id}` — delivers a user decision
/// (`run` / `skip` / `abort`) into the one-shot channel that the paused
/// node is awaiting. 404 if no matching pending approval exists (e.g. the
/// node already timed out or the run was cancelled).
async fn submit_approval(
    State(state): State<AppState>,
    Path((run_id, node_id)): Path<(Uuid, String)>,
    Json(req): Json<ApproveReq>,
) -> Response {
    if state.approvals.submit(run_id, &node_id, req.decision).await {
        StatusCode::ACCEPTED.into_response()
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no pending approval for this run/node" })),
        )
            .into_response()
    }
}

/// `POST /api/runs/{id}/cancel` — flips the run's cancellation token. The
/// executor notices at the next wave boundary and node-level `select!`
/// bodies return `NodeError::Cancelled`.
async fn cancel_run(State(state): State<AppState>, Path(id): Path<Uuid>) -> Response {
    match state.runs.get(id).await {
        Some(h) => {
            h.cancel.cancel();
            StatusCode::ACCEPTED.into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "run not found" })),
        )
            .into_response(),
    }
}

// ─── WebSocket: live run events ────────────────────────────────────────────

/// `GET /ws/runs/{id}` (WebSocket upgrade) — live event stream for a run.
async fn ws_run(
    ws: WebSocketUpgrade,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, id, state))
}

/// Handshake + delivery loop for a WS subscriber. Implements the
/// exactly-once invariant:
///
/// 1. Subscribe to the run's broadcast first (so nothing live is missed
///    between snapshot and live loop).
/// 2. Snapshot `MAX(id)` on `run_events` as a DB cutoff.
/// 3. Replay all persisted events with `id <= cutoff` in order, tracking
///    `last_seen`.
/// 4. If the replay already contained the final `run_finished`, close.
/// 5. Otherwise enter the live loop, dropping any broadcast envelope whose
///    `seq <= last_seen` (those were just replayed from DB).
///
/// See `tests/ws_resync.rs` for the invariant pressure test.
async fn handle_ws(mut socket: WebSocket, run_id: Uuid, state: AppState) {
    let Some(handle) = state.runs.get(run_id).await else {
        let _ = socket
            .send(Message::Text(
                json!({"type": "error", "error": "run not found"})
                    .to_string()
                    .into(),
            ))
            .await;
        return;
    };

    // (1) Subscribe FIRST — so no live event is lost that arrives after
    //     the DB snapshot.
    let mut rx = handle.events.subscribe();

    // (2) Snapshot the cutoff: everything up to here comes from the DB,
    //     everything after comes from the broadcast. In the live loop we
    //     drop events with seq <= last_seen.
    let cutoff: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM run_events WHERE run_id = ?")
            .bind(run_id.to_string())
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

    let past: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, payload_json, kind FROM run_events \
         WHERE run_id = ? AND id <= ? ORDER BY id ASC",
    )
    .bind(run_id.to_string())
    .bind(cutoff)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut last_seen: i64 = 0;
    let mut saw_finished_in_replay = false;
    for (id, payload, kind) in past {
        if socket.send(Message::Text(payload.into())).await.is_err() {
            return;
        }
        last_seen = id;
        if kind == "run_finished" {
            saw_finished_in_replay = true;
        }
    }

    // (3) Run already finished during replay → close cleanly. We do NOT
    //     rely on the in-memory status (race with the relay task); we use
    //     whether the replay itself contained the terminal event.
    if saw_finished_in_replay {
        let _ = socket.send(Message::Close(Some(close_normal()))).await;
        return;
    }

    loop {
        tokio::select! {
            recv = rx.recv() => match recv {
                Ok((seq, ev)) => {
                    if seq <= last_seen { continue; }      // dedupe
                    last_seen = seq;
                    let is_final = matches!(ev, RunEvent::RunFinished { .. });
                    let payload = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
                    if socket.send(Message::Text(payload.into())).await.is_err() { break; }
                    if is_final {
                        let _ = socket.send(Message::Close(Some(close_normal()))).await;
                        break;
                    }
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            msg = socket.recv() => match msg {
                None | Some(Err(_)) => break,
                Some(Ok(Message::Close(_))) => break,
                _ => {}
            }
        }
    }
}

fn close_normal() -> CloseFrame {
    CloseFrame {
        code: 1000,
        reason: "run finished".into(),
    }
}
