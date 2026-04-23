//! Cron scheduler: extracts `trigger.cron` expressions from workflows stored
//! in the DB and starts a run on fire.
//!
//! API: `sync(state)` reloads everything. CRUD handlers call `sync` after
//! every change. Simple, but plenty for a single-user scope.

use crate::api::AppState;
use crate::runs;
use anyhow::{Context, Result};
use ff_core::Workflow;
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::RwLock;
use tokio_cron_scheduler::{Job, JobScheduler};
use uuid::Uuid;

pub struct Scheduler {
    inner: JobScheduler,
    /// workflow_id → job_uuid; exactly one cron job per workflow.
    jobs: RwLock<HashMap<Uuid, Uuid>>,
}

impl Scheduler {
    pub async fn start() -> Result<Arc<Self>> {
        let inner = JobScheduler::new().await.context("create scheduler")?;
        inner.start().await.context("start scheduler")?;
        Ok(Arc::new(Self {
            inner,
            jobs: RwLock::new(HashMap::new()),
        }))
    }

    /// Remove every existing job and rebuild from the DB.
    pub async fn sync(&self, state: AppState) -> Result<()> {
        let mut jobs = self.jobs.write().await;
        for (_, job_id) in jobs.drain() {
            if let Err(e) = self.inner.remove(&job_id).await {
                tracing::warn!(%job_id, error = %e, "scheduler: remove old job failed");
            }
        }

        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, dag_json FROM workflows WHERE enabled = 1")
                .fetch_all(&state.db)
                .await
                .context("load enabled workflows")?;

        let mut scheduled = 0usize;
        for (id_str, dag_json) in rows {
            let Ok(workflow_id) = Uuid::parse_str(&id_str) else {
                tracing::warn!(%id_str, "skip workflow with unparseable id");
                continue;
            };
            let Ok(wf): std::result::Result<Workflow, _> = serde_json::from_str(&dag_json) else {
                tracing::warn!(%workflow_id, "skip workflow with unparseable dag_json");
                continue;
            };
            let Some(expr) = extract_cron_expr(&wf) else {
                continue;
            };
            let normalized = normalize_cron(&expr);

            let state_for_job = state.clone();
            let job_res = Job::new_async(normalized.as_str(), move |_uuid, _l| {
                let state = state_for_job.clone();
                Box::pin(async move {
                    fire_workflow(state, workflow_id).await;
                })
            });

            match job_res {
                Ok(job) => match self.inner.add(job).await {
                    Ok(job_id) => {
                        jobs.insert(workflow_id, job_id);
                        scheduled += 1;
                        tracing::info!(%workflow_id, cron = %normalized, "scheduled cron");
                    }
                    Err(e) => {
                        tracing::warn!(%workflow_id, error = %e, "scheduler: add job failed");
                    }
                },
                Err(e) => {
                    tracing::warn!(%workflow_id, expr = %normalized, error = %e, "scheduler: invalid cron expression");
                }
            }
        }
        tracing::info!(scheduled, "scheduler synced");
        Ok(())
    }
}

/// Find the (first) `trigger.cron` node in the DAG and pull its expression.
fn extract_cron_expr(wf: &Workflow) -> Option<String> {
    for node in &wf.nodes {
        if node.kind == "trigger.cron" {
            if let Some(expr) = node.config.get("expression").and_then(|v| v.as_str()) {
                return Some(expr.to_string());
            }
        }
    }
    None
}

/// 5-field cron → 6-field (seconds=0 prepended). Pass anything else through unchanged.
fn normalize_cron(expr: &str) -> String {
    let n = expr.split_whitespace().count();
    if n == 5 {
        format!("0 {expr}")
    } else {
        expr.to_string()
    }
}

/// Cron tick: reload the workflow from the DB (in case it was edited) and start a run.
async fn fire_workflow(state: AppState, workflow_id: Uuid) {
    match load_enabled_workflow(&state.db, workflow_id).await {
        Err(e) => tracing::warn!(%workflow_id, error = %e, "cron fire: load failed"),
        Ok(None) => tracing::info!(%workflow_id, "cron fire: workflow disabled or gone, skip"),
        Ok(Some(wf)) => {
            tracing::info!(%workflow_id, name = %wf.name, "cron fire");
            if let Err(e) = runs::start_run(&state, wf, serde_json::Value::Null, "cron").await {
                tracing::warn!(%workflow_id, error = %e, "cron fire: start_run failed");
            }
        }
    }
}

async fn load_enabled_workflow(db: &SqlitePool, id: Uuid) -> Result<Option<Workflow>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT dag_json FROM workflows WHERE id = ? AND enabled = 1")
            .bind(id.to_string())
            .fetch_optional(db)
            .await?;
    match row {
        None => Ok(None),
        Some((dag_json,)) => Ok(Some(serde_json::from_str(&dag_json)?)),
    }
}
