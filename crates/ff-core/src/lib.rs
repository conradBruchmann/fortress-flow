// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! ff-core — workflow schema, node trait, events, registry.

pub mod templating;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use thiserror::Error;
use tokio::sync::{mpsc::UnboundedSender, oneshot, RwLock};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Human-readable identifier for a node within a workflow. Must be unique
/// per-workflow; by convention snake_case.
pub type NodeId = String;

/// A DAG of nodes connected by edges — the unit of work that the executor
/// runs. Serialized to JSON in the UI, in the DB (`workflows.dag_json`), and
/// over the wire.
///
/// - `id` is a random UUID the first time a workflow is saved; subsequent
///   saves of the same workflow keep the same id.
/// - `nodes` and `edges` together must form a DAG — the executor rejects
///   cycles and dangling edges.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workflow {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub name: String,
    pub nodes: Vec<NodeSpec>,
    #[serde(default)]
    pub edges: Vec<Edge>,
}

/// One node in a workflow. `kind` selects the behavior (e.g. `"http.request"`,
/// `"llm.call"`); `config` is the per-kind parameters and must match the
/// `kind`'s JSON schema as declared by the `Node` implementation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeSpec {
    pub id: NodeId,
    pub kind: String,
    #[serde(default)]
    pub config: serde_json::Value,
}

/// A directed dependency: `to` runs after `from` has produced its output.
/// `branch` is reserved for future conditional routing (not yet used by the
/// executor — v1 always follows every edge).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Edge {
    pub from: NodeId,
    pub to: NodeId,
    #[serde(default)]
    pub branch: Option<String>,
}

// ─── Events ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Running => "running",
            RunStatus::Succeeded => "succeeded",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
        }
    }
}

/// Every observable action the executor takes during a run is emitted as a
/// `RunEvent`. Events are:
///
/// 1. Sent through the executor's `mpsc::UnboundedSender<RunEvent>`.
/// 2. Persisted to `run_events` (the rowid becomes the sequence number used
///    for WebSocket dedup).
/// 3. Broadcast over `tokio::sync::broadcast` to live subscribers.
/// 4. Serialized to JSON over the `/ws/runs/{id}` socket.
///
/// The `#[serde(tag = "type")]` means the JSON wire format is
/// `{"type": "node_started", "run_id": "...", ...}` — snake_case tag per
/// variant.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunEvent {
    RunStarted {
        run_id: Uuid,
        ts: String,
    },
    NodeStarted {
        run_id: Uuid,
        node_id: NodeId,
        kind: String,
        ts: String,
    },
    NodeSucceeded {
        run_id: Uuid,
        node_id: NodeId,
        output: serde_json::Value,
        ts: String,
    },
    NodeFailed {
        run_id: Uuid,
        node_id: NodeId,
        error: String,
        ts: String,
    },
    Log {
        run_id: Uuid,
        node_id: NodeId,
        level: String,
        message: String,
        ts: String,
    },
    /// Incremental output (token stream, download progress, …). Deltas are
    /// accumulated in-place by the client, not rendered as separate lines.
    NodeProgress {
        run_id: Uuid,
        node_id: NodeId,
        delta: String,
        ts: String,
    },
    /// Node is waiting for approval (e.g. `shell.exec`). Frontend shows a
    /// modal; user decides Run/Skip/Abort.
    AwaitingApproval {
        run_id: Uuid,
        node_id: NodeId,
        command: String,
        description: String,
        ts: String,
    },
    /// Node was skipped (not executed) because at least one upstream node
    /// failed or was itself skipped. `reason` names the concrete blockers so
    /// the UI can say "blocked by: fetch_x".
    NodeSkipped {
        run_id: Uuid,
        node_id: NodeId,
        reason: String,
        ts: String,
    },
    RunFinished {
        run_id: Uuid,
        status: RunStatus,
        /// Merge of all leaf-node outputs, keyed by node_id.
        /// `{}` if the run produced nothing usable (failed early, cancelled).
        #[serde(default)]
        output: serde_json::Value,
        ts: String,
    },
}

impl RunEvent {
    pub fn kind_tag(&self) -> &'static str {
        match self {
            RunEvent::RunStarted { .. } => "run_started",
            RunEvent::NodeStarted { .. } => "node_started",
            RunEvent::NodeSucceeded { .. } => "node_succeeded",
            RunEvent::NodeFailed { .. } => "node_failed",
            RunEvent::Log { .. } => "log",
            RunEvent::NodeProgress { .. } => "node_progress",
            RunEvent::AwaitingApproval { .. } => "awaiting_approval",
            RunEvent::NodeSkipped { .. } => "node_skipped",
            RunEvent::RunFinished { .. } => "run_finished",
        }
    }

    pub fn node_id(&self) -> Option<&str> {
        match self {
            RunEvent::NodeStarted { node_id, .. }
            | RunEvent::NodeSucceeded { node_id, .. }
            | RunEvent::NodeFailed { node_id, .. }
            | RunEvent::Log { node_id, .. }
            | RunEvent::NodeProgress { node_id, .. }
            | RunEvent::AwaitingApproval { node_id, .. }
            | RunEvent::NodeSkipped { node_id, .. } => Some(node_id.as_str()),
            _ => None,
        }
    }
}

pub fn now_rfc3339() -> String {
    use time::format_description::well_known::Rfc3339;
    time::OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| String::from("1970-01-01T00:00:00Z"))
}

// ─── Run context ───────────────────────────────────────────────────────────

pub type EventTx = UnboundedSender<RunEvent>;

/// Per-node-execution context passed by the executor into `Node::execute`.
/// Holds everything a node might need from the runtime: what run it's part
/// of, how to emit events, how to notice cancellation, and how to ask for
/// user approval.
///
/// `RunCtx` is cheap to clone (all fields are `Arc` or already cheap-clone),
/// and the executor constructs a fresh one for every node execution.
#[derive(Clone)]
pub struct RunCtx {
    pub run_id: Uuid,
    pub node_id: NodeId,
    pub events: EventTx,
    pub cancel: CancellationToken,
    pub approvals: Arc<ApprovalRegistry>,
}

impl RunCtx {
    pub fn emit(&self, ev: RunEvent) {
        let _ = self.events.send(ev);
    }

    pub fn log(&self, level: &str, message: impl Into<String>) {
        self.emit(RunEvent::Log {
            run_id: self.run_id,
            node_id: self.node_id.clone(),
            level: level.to_string(),
            message: message.into(),
            ts: now_rfc3339(),
        });
    }

    pub fn progress(&self, delta: impl Into<String>) {
        self.emit(RunEvent::NodeProgress {
            run_id: self.run_id,
            node_id: self.node_id.clone(),
            delta: delta.into(),
            ts: now_rfc3339(),
        });
    }

    /// Emits `awaiting_approval` and waits for the user's decision.
    /// Cancellation of the run resolves the wait immediately with `NodeError::Cancelled`.
    pub async fn await_approval(
        &self,
        command: impl Into<String>,
        description: impl Into<String>,
    ) -> Result<ApprovalDecision, NodeError> {
        let rx = self.approvals.request(self.run_id, &self.node_id).await;
        self.emit(RunEvent::AwaitingApproval {
            run_id: self.run_id,
            node_id: self.node_id.clone(),
            command: command.into(),
            description: description.into(),
            ts: now_rfc3339(),
        });
        tokio::select! {
            _ = self.cancel.cancelled() => {
                // Clean up the registry entry so a later approval call doesn't send into the void.
                self.approvals.forget(self.run_id, &self.node_id).await;
                Err(NodeError::Cancelled)
            }
            res = rx => match res {
                Ok(d) => Ok(d),
                Err(_) => Err(NodeError::ExecutionFailed(
                    "approval channel closed before decision".into(),
                )),
            }
        }
    }
}

// ─── Approval infra ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    Run,
    Skip,
    Abort,
}

/// Per-process registry. For each `(run_id, node_id)` it holds the
/// `oneshot::Sender` that the node is waiting on. `submit` consumes the
/// entry; a second decision for the same pair returns `false` (noop).
#[derive(Default)]
pub struct ApprovalRegistry {
    pending: RwLock<HashMap<(Uuid, NodeId), oneshot::Sender<ApprovalDecision>>>,
}

impl ApprovalRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn request(
        &self,
        run_id: Uuid,
        node_id: &str,
    ) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        self.pending
            .write()
            .await
            .insert((run_id, node_id.to_string()), tx);
        rx
    }

    pub async fn submit(&self, run_id: Uuid, node_id: &str, decision: ApprovalDecision) -> bool {
        match self
            .pending
            .write()
            .await
            .remove(&(run_id, node_id.to_string()))
        {
            Some(tx) => tx.send(decision).is_ok(),
            None => false,
        }
    }

    pub async fn forget(&self, run_id: Uuid, node_id: &str) {
        self.pending
            .write()
            .await
            .remove(&(run_id, node_id.to_string()));
    }
}

// ─── Credentials ───────────────────────────────────────────────────────────

/// Resolved auth data produced by `CredentialResolver::resolve` from an
/// encrypted credential profile. Consumed by nodes that make outbound
/// authenticated requests (e.g. `http.request`).
///
/// The `Debug` impl deliberately redacts secret material so tokens and
/// passwords don't leak into `tracing` output or panic messages.
#[derive(Clone)]
pub enum AuthData {
    Bearer { token: String },
    ApiKey { header: String, value: String },
    Basic { username: String, password: String },
}

impl std::fmt::Debug for AuthData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bearer { .. } => write!(f, "AuthData::Bearer {{ token: <redacted> }}"),
            Self::ApiKey { header, .. } => write!(
                f,
                "AuthData::ApiKey {{ header: {header:?}, value: <redacted> }}"
            ),
            Self::Basic { username, .. } => write!(
                f,
                "AuthData::Basic {{ username: {username:?}, password: <redacted> }}"
            ),
        }
    }
}

/// Trait implemented by the server-side credential store. Nodes (e.g.
/// `http.request`) are handed `Arc<dyn CredentialResolver>`.
#[async_trait]
pub trait CredentialResolver: Send + Sync {
    async fn resolve(&self, name: &str) -> Result<AuthData, String>;
}

// ─── Node trait + registry ─────────────────────────────────────────────────

/// The plugin contract for everything that runs inside the executor.
///
/// A `Node` is a shared, stateless-ish instance (held in the `NodeRegistry`
/// — one instance is reused across all runs). Any per-run state must come
/// from the `config` argument of `execute` or from the upstream `input`;
/// mutable state inside `&self` would be observable across concurrent runs
/// and is almost always a bug.
///
/// # Implementing a node
///
/// - `kind()` returns the stable string identifier (e.g. `"http.request"`,
///   `"vector.query"`). Users reference this in their workflow JSON.
/// - `schema()` returns a JSON Schema describing the shape of `config`. The
///   planner uses this to validate LLM output; the UI can use it to render
///   forms.
/// - `execute()` is the hot path. Receives the per-node `config` and the
///   merged upstream `input`, returns the node's output value.
/// - `requires_approval()` returns `true` for nodes (like `shell.exec`)
///   whose work must be gated by user confirmation. The executor honors
///   approvals via `RunCtx::await_approval`.
#[async_trait]
pub trait Node: Send + Sync {
    fn kind(&self) -> &'static str;
    fn schema(&self) -> serde_json::Value;
    fn requires_approval(&self, _config: &serde_json::Value) -> bool {
        false
    }
    async fn execute(
        &self,
        config: &serde_json::Value,
        input: serde_json::Value,
        ctx: &RunCtx,
    ) -> Result<serde_json::Value, NodeError>;
}

#[derive(Debug, Error)]
pub enum NodeError {
    #[error("invalid config: {0}")]
    InvalidConfig(String),
    #[error("execution failed: {0}")]
    ExecutionFailed(String),
    #[error("cancelled")]
    Cancelled,
}

/// Kind → `Arc<dyn Node>` lookup, populated at startup by
/// [`ff-nodes::default_registry`]. The executor uses this to resolve a
/// `NodeSpec.kind` to the concrete implementation, and the planner walks it
/// to build the system-prompt catalog of available nodes.
///
/// Nodes are instantiated once per process and shared — see [`Node`] for the
/// implications.
#[derive(Default)]
pub struct NodeRegistry {
    by_kind: HashMap<String, Arc<dyn Node>>,
}

impl NodeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<N: Node + 'static>(&mut self, node: N) {
        self.by_kind.insert(node.kind().to_string(), Arc::new(node));
    }

    pub fn get(&self, kind: &str) -> Option<Arc<dyn Node>> {
        self.by_kind.get(kind).cloned()
    }

    pub fn kinds(&self) -> impl Iterator<Item = &str> {
        self.by_kind.keys().map(String::as_str)
    }
}
