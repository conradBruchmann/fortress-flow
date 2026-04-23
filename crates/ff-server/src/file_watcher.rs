//! Filesystem-watcher subsystem — counterpart to the cron scheduler.
//!
//! On `sync`, loads all enabled workflows with `trigger.filewatch` nodes and
//! spawns a debounced watcher per node. Filesystem events are routed from a
//! handler thread in the `notify` crate to a tokio task that then calls
//! `runs::start_run(..., "filewatch")`.

use crate::api::AppState;
use crate::runs;
use anyhow::{Context, Result};
use ff_core::{now_rfc3339, Workflow};
use notify::RecursiveMode;
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, Debouncer};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{mpsc, RwLock};
use uuid::Uuid;

#[derive(Deserialize, Clone)]
struct FilewatchCfg {
    path: String,
    #[serde(default)]
    recursive: bool,
    #[serde(default)]
    debounce_ms: Option<u64>,
    #[serde(default)]
    glob: Option<String>,
}

struct WatcherSlot {
    _debouncer: Debouncer<notify::RecommendedWatcher>,
    _pump: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub struct FileWatcher {
    watchers: RwLock<HashMap<(Uuid, String), WatcherSlot>>,
}

impl FileWatcher {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Drop every watcher and rebuild from the DB.
    pub async fn sync(&self, state: AppState) -> Result<()> {
        self.watchers.write().await.clear();

        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, dag_json FROM workflows WHERE enabled = 1")
                .fetch_all(&state.db)
                .await
                .context("load enabled workflows")?;

        let mut active = 0usize;
        for (id_str, dag_json) in rows {
            let Ok(workflow_id) = Uuid::parse_str(&id_str) else {
                continue;
            };
            let Ok(wf): std::result::Result<Workflow, _> = serde_json::from_str(&dag_json) else {
                continue;
            };
            for node in &wf.nodes {
                if node.kind != "trigger.filewatch" {
                    continue;
                }
                let Ok(cfg) = serde_json::from_value::<FilewatchCfg>(node.config.clone()) else {
                    tracing::warn!(%workflow_id, node_id = %node.id, "filewatch: invalid config, skipping");
                    continue;
                };
                match self
                    .spawn_watcher(state.clone(), workflow_id, node.id.clone(), cfg)
                    .await
                {
                    Ok(slot) => {
                        self.watchers
                            .write()
                            .await
                            .insert((workflow_id, node.id.clone()), slot);
                        active += 1;
                    }
                    Err(e) => {
                        tracing::warn!(%workflow_id, node_id = %node.id, error = %e, "filewatch: spawn failed");
                    }
                }
            }
        }
        tracing::info!(active, "filewatch synced");
        Ok(())
    }

    async fn spawn_watcher(
        &self,
        state: AppState,
        workflow_id: Uuid,
        node_id: String,
        cfg: FilewatchCfg,
    ) -> Result<WatcherSlot> {
        let path = expand_home(&cfg.path);
        if !path.exists() {
            anyhow::bail!("path does not exist: {}", path.display());
        }
        let recursive = if cfg.recursive {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        let debounce = Duration::from_millis(cfg.debounce_ms.unwrap_or(500));

        let (tx, mut rx) = mpsc::unbounded_channel::<DebounceEventResult>();

        let tx_for_handler = tx.clone();
        let mut debouncer = new_debouncer(debounce, move |res: DebounceEventResult| {
            let _ = tx_for_handler.send(res);
        })
        .context("create debouncer")?;
        debouncer
            .watcher()
            .watch(&path, recursive)
            .with_context(|| format!("watch {}", path.display()))?;

        let glob_matcher = compile_glob(cfg.glob.as_deref());

        let state_for_task = state.clone();
        let workflow_id_for_task = workflow_id;
        let node_id_for_task = node_id.clone();
        let pump = tokio::spawn(async move {
            while let Some(res) = rx.recv().await {
                let events = match res {
                    Ok(e) => e,
                    Err(errs) => {
                        tracing::warn!(?errs, "filewatch: debouncer error");
                        continue;
                    }
                };
                for ev in events {
                    if let Some(matcher) = &glob_matcher {
                        let name = ev
                            .path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or_default();
                        if !matcher(name) {
                            continue;
                        }
                    }
                    fire_run(
                        state_for_task.clone(),
                        workflow_id_for_task,
                        &node_id_for_task,
                        &ev.path,
                    )
                    .await;
                }
            }
        });

        tracing::info!(%workflow_id, %node_id, path = %path.display(), "filewatch started");

        Ok(WatcherSlot {
            _debouncer: debouncer,
            _pump: pump,
        })
    }
}

async fn fire_run(state: AppState, workflow_id: Uuid, node_id: &str, path: &Path) {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT dag_json FROM workflows WHERE id = ? AND enabled = 1")
            .bind(workflow_id.to_string())
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);
    let Some((dag_json,)) = row else {
        tracing::info!(%workflow_id, "filewatch fire: workflow disabled or gone");
        return;
    };
    let Ok(wf) = serde_json::from_str::<Workflow>(&dag_json) else {
        tracing::warn!(%workflow_id, "filewatch fire: corrupt dag_json");
        return;
    };

    let input = json!({
        "event": "change",
        "path": path.display().to_string(),
        "filename": path.file_name().and_then(|s| s.to_str()).unwrap_or(""),
        "trigger_node_id": node_id,
        "fired_at": now_rfc3339(),
    });

    if let Err(e) = runs::start_run(&state, wf, input, "filewatch").await {
        tracing::warn!(%workflow_id, error = %e, "filewatch fire: start_run failed");
    }
}

fn expand_home(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    }
    if raw == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(raw)
}

type GlobMatcher = Box<dyn Fn(&str) -> bool + Send + Sync>;

/// Builds a simple glob matcher for filenames (not full paths).
/// Typical patterns: `*.pdf`, `foo.*`, `*`, or an exact filename.
fn compile_glob(pattern: Option<&str>) -> Option<GlobMatcher> {
    let pat = pattern?.to_string();
    Some(Box::new(move |name: &str| simple_match(&pat, name)))
}

fn simple_match(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix('*') {
        if !suffix.contains('*') && !suffix.contains('?') {
            return name.ends_with(suffix);
        }
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        if !prefix.contains('*') && !prefix.contains('?') {
            return name.starts_with(prefix);
        }
    }
    if !pattern.contains('*') && !pattern.contains('?') {
        return name == pattern;
    }
    // Fallback: wildcard in the middle — not needed for us in M7c yet.
    tracing::warn!(%pattern, "glob: complex pattern, falling back to always-match");
    true
}
