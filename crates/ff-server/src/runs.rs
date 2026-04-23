//! In-memory registry of active runs + start logic.
//!
//! Strategy: the executor emits events over mpsc. A relay task
//! (a) broadcasts live to WS subscribers, (b) persists to `run_events`,
//! (c) on `RunFinished` updates the `runs` row + in-memory status.

use crate::api::AppState;
use anyhow::Result;
use ff_core::{RunEvent, RunStatus, Workflow};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{broadcast, mpsc, RwLock};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const DEFAULT_BROADCAST_BUFFER: usize = 1024;

/// Capacity of the per-run broadcast channel. Resolution order:
/// `$FF_WS_BROADCAST_CAP` if set and parseable, else 1024. Clamped to
/// 64..=65536 so a stray env var can't starve a slow subscriber nor
/// exhaust memory.
fn broadcast_buffer() -> usize {
    std::env::var("FF_WS_BROADCAST_CAP")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_BROADCAST_BUFFER)
        .clamp(64, 65_536)
}

/// Live event tagged with the DB sequence id. Via that id the WS handler
/// deduplicates against the DB replay layer, so events aren't delivered
/// twice on late subscribe.
pub type EventEnvelope = (i64, RunEvent);

#[derive(Clone)]
pub struct RunHandle {
    pub run_id: Uuid,
    pub workflow: Arc<Workflow>,
    pub input: Value,
    pub started_at: String,
    pub cancel: CancellationToken,
    pub events: broadcast::Sender<EventEnvelope>,
    pub status: Arc<RwLock<RunStatus>>,
    pub finished_at: Arc<RwLock<Option<String>>>,
}

#[derive(Default, Clone)]
pub struct RunRegistry {
    inner: Arc<RwLock<HashMap<Uuid, RunHandle>>>,
}

impl RunRegistry {
    pub async fn insert(&self, h: RunHandle) {
        self.inner.write().await.insert(h.run_id, h);
    }
    pub async fn get(&self, id: Uuid) -> Option<RunHandle> {
        self.inner.read().await.get(&id).cloned()
    }
}

pub async fn start_run(
    state: &AppState,
    workflow: Workflow,
    input: Value,
    trigger_kind: &str,
) -> Result<Uuid> {
    let run_id = Uuid::new_v4();
    let (tx, rx) = mpsc::unbounded_channel::<RunEvent>();
    let (bcast_tx, _) = broadcast::channel::<EventEnvelope>(broadcast_buffer());
    let cancel = CancellationToken::new();
    let started = ff_core::now_rfc3339();

    let handle = RunHandle {
        run_id,
        workflow: Arc::new(workflow.clone()),
        input: input.clone(),
        started_at: started.clone(),
        cancel: cancel.clone(),
        events: bcast_tx.clone(),
        status: Arc::new(RwLock::new(RunStatus::Running)),
        finished_at: Arc::new(RwLock::new(None)),
    };
    state.runs.insert(handle).await;

    let dag_json = serde_json::to_string(&workflow)?;
    let input_str = input.to_string();

    sqlx::query(
        "INSERT INTO workflows (id, name, dag_json) VALUES (?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET dag_json = excluded.dag_json, \
         updated_at = datetime('now')",
    )
    .bind(workflow.id.to_string())
    .bind(&workflow.name)
    .bind(&dag_json)
    .execute(&state.db)
    .await?;

    sqlx::query(
        "INSERT INTO runs (id, workflow_id, status, started_at, trigger_kind, input_json) \
         VALUES (?, ?, 'running', ?, ?, ?)",
    )
    .bind(run_id.to_string())
    .bind(workflow.id.to_string())
    .bind(&started)
    .bind(trigger_kind)
    .bind(&input_str)
    .execute(&state.db)
    .await?;

    spawn_relay(state.clone(), run_id, rx, bcast_tx);

    let registry = state.node_registry.clone();
    let approvals = state.approvals.clone();
    let cancel_for_task = cancel;
    tokio::spawn(async move {
        ff_executor::execute(
            &workflow,
            input,
            run_id,
            registry,
            approvals,
            tx,
            cancel_for_task,
        )
        .await;
    });

    Ok(run_id)
}

fn spawn_relay(
    state: AppState,
    run_id: Uuid,
    mut rx: mpsc::UnboundedReceiver<RunEvent>,
    bcast: broadcast::Sender<EventEnvelope>,
) {
    tokio::spawn(async move {
        while let Some(ev) = rx.recv().await {
            // (a) Persist-first — the DB rowid is the sequence number.
            let payload = serde_json::to_string(&ev).unwrap_or_else(|_| "{}".into());
            let kind = ev.kind_tag();
            let node_id = ev.node_id().unwrap_or("_run").to_string();
            let res = sqlx::query(
                "INSERT INTO run_events (run_id, node_id, kind, payload_json) \
                 VALUES (?, ?, ?, ?)",
            )
            .bind(run_id.to_string())
            .bind(&node_id)
            .bind(kind)
            .bind(&payload)
            .execute(&state.db)
            .await;
            let seq = match res {
                Ok(r) => r.last_insert_rowid(),
                Err(e) => {
                    tracing::warn!(%run_id, error = %e, "persist run_event failed; skipping broadcast");
                    continue;
                }
            };

            // (b) Broadcast after persist — WS deduplicates by seq.
            let _ = bcast.send((seq, ev.clone()));

            // (c) Final status + merged leaf output.
            if let RunEvent::RunFinished {
                status, ts, output, ..
            } = &ev
            {
                let _ = sqlx::query(
                    "UPDATE runs SET status = ?, finished_at = ?, output_json = ? WHERE id = ?",
                )
                .bind(status.as_str())
                .bind(ts)
                .bind(output.to_string())
                .bind(run_id.to_string())
                .execute(&state.db)
                .await;

                if let Some(h) = state.runs.get(run_id).await {
                    *h.status.write().await = *status;
                    *h.finished_at.write().await = Some(ts.clone());
                }
            }
        }
    });
}
