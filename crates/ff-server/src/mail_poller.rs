// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! IMAP poller subsystem — counterpart to the cron scheduler and file
//! watcher. On `sync`, loads every enabled workflow with `trigger.mail`
//! nodes and spawns one polling task per `(workflow_id, node_id)`.
//!
//! Per iteration the task:
//! 1. Resolves the node's `credential` to `AuthData::Basic { username, password }`.
//! 2. Connects to `host:port` over TLS (via `native-tls`) inside a
//!    `spawn_blocking` so the sync `imap` crate doesn't stall the runtime.
//! 3. Selects `folder`, loads UIDVALIDITY + max-seen UID from SQLite.
//!    If UIDVALIDITY changed, the state is reset (the server renumbered
//!    messages — we can't reliably tell what's new, so we re-baseline).
//! 4. Fetches envelope + body for every UID strictly above `last_uid`.
//! 5. Parses each message with `mail-parser` and calls
//!    [`runs::start_run`] with a JSON payload containing subject, from,
//!    to, date, body_text / body_html, and headers.
//! 6. Saves the new `last_uid` + `uidvalidity` back to SQLite before
//!    returning so a crash mid-batch doesn't lose state.
//! 7. Sleeps for `poll_interval_secs`, cancelable.

use crate::api::AppState;
use crate::runs;
use anyhow::{Context, Result};
use ff_core::{now_rfc3339, AuthData, CredentialResolver, Workflow};
use mail_parser::MessageParser;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Deserialize, Clone)]
struct MailCfg {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    credential: String,
    #[serde(default = "default_folder")]
    folder: String,
    #[serde(default = "default_poll")]
    poll_interval_secs: u64,
    #[serde(default = "default_tls")]
    tls: bool,
}

fn default_port() -> u16 {
    993
}
fn default_folder() -> String {
    "INBOX".into()
}
fn default_poll() -> u64 {
    120
}
fn default_tls() -> bool {
    true
}

struct PollerSlot {
    _task: tokio::task::JoinHandle<()>,
    cancel: CancellationToken,
}

#[derive(Default)]
pub struct MailPoller {
    pollers: RwLock<HashMap<(Uuid, String), PollerSlot>>,
}

impl MailPoller {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Cancel every running poller and rebuild from the DB.
    pub async fn sync(&self, state: AppState) -> Result<()> {
        {
            let mut map = self.pollers.write().await;
            for (_, slot) in map.drain() {
                slot.cancel.cancel();
            }
        }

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
                if node.kind != "trigger.mail" {
                    continue;
                }
                let Ok(cfg) = serde_json::from_value::<MailCfg>(node.config.clone()) else {
                    tracing::warn!(%workflow_id, node_id = %node.id, "mail: invalid config, skipping");
                    continue;
                };
                let cancel = CancellationToken::new();
                let task = spawn_poller(
                    state.clone(),
                    workflow_id,
                    node.id.clone(),
                    cfg,
                    cancel.clone(),
                );
                self.pollers.write().await.insert(
                    (workflow_id, node.id.clone()),
                    PollerSlot {
                        _task: task,
                        cancel,
                    },
                );
                active += 1;
            }
        }
        tracing::info!(active, "mail poller synced");
        Ok(())
    }
}

fn spawn_poller(
    state: AppState,
    workflow_id: Uuid,
    node_id: String,
    cfg: MailCfg,
    cancel: CancellationToken,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        tracing::info!(%workflow_id, %node_id, host = %cfg.host, folder = %cfg.folder, "mail poller started");
        loop {
            if cancel.is_cancelled() {
                break;
            }
            if let Err(e) = poll_once(&state, workflow_id, &node_id, &cfg).await {
                tracing::warn!(%workflow_id, %node_id, error = %e, "mail poll failed");
            }
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_secs(cfg.poll_interval_secs)) => {}
            }
        }
        tracing::info!(%workflow_id, %node_id, "mail poller stopped");
    })
}

async fn poll_once(
    state: &AppState,
    workflow_id: Uuid,
    node_id: &str,
    cfg: &MailCfg,
) -> Result<()> {
    // Resolve the Basic credential — IMAP needs username + password.
    let (username, password) = match state.credentials.resolve(&cfg.credential).await {
        Ok(AuthData::Basic { username, password }) => (username, password),
        Ok(_) => {
            anyhow::bail!(
                "credential '{}' is not a Basic (username+password) profile",
                cfg.credential
            )
        }
        Err(e) => anyhow::bail!("credential '{}': {}", cfg.credential, e),
    };

    // Load last-seen state.
    let (last_uid, last_uidvalidity) =
        load_state(&state.db, workflow_id, node_id, &cfg.folder).await?;

    let host = cfg.host.clone();
    let port = cfg.port;
    let folder = cfg.folder.clone();
    let use_tls = cfg.tls;

    // Sync IMAP work off the runtime.
    let poll_result = tokio::task::spawn_blocking(move || {
        fetch_new_messages(
            &host,
            port,
            use_tls,
            &username,
            &password,
            &folder,
            last_uid,
            last_uidvalidity,
        )
    })
    .await
    .context("imap task panicked")??;

    // Rebaseline (first run or UIDVALIDITY change): persist the current max
    // UID as "already seen" and return without firing runs.
    if let Some(rebaseline) = poll_result.rebaseline_uid {
        save_state(
            &state.db,
            workflow_id,
            node_id,
            &cfg.folder,
            rebaseline,
            poll_result.uidvalidity,
        )
        .await?;
        tracing::info!(
            %workflow_id, %node_id,
            rebaseline,
            uidvalidity = poll_result.uidvalidity,
            "mail: re-baselined (first run or UIDVALIDITY change)"
        );
        return Ok(());
    }

    // Fire one run per new message. Uid monotonic: we never go backwards.
    let mut max_uid = last_uid;
    for msg in &poll_result.messages {
        if let Err(e) = fire_run(state, workflow_id, node_id, msg).await {
            tracing::warn!(%workflow_id, %node_id, uid = msg.uid, error = %e, "mail: start_run failed");
            break;
        }
        max_uid = max_uid.max(msg.uid);
    }

    if max_uid != last_uid {
        save_state(
            &state.db,
            workflow_id,
            node_id,
            &cfg.folder,
            max_uid,
            poll_result.uidvalidity,
        )
        .await?;
    }

    if !poll_result.messages.is_empty() {
        tracing::info!(
            %workflow_id,
            %node_id,
            count = poll_result.messages.len(),
            "mail: delivered new messages"
        );
    }

    Ok(())
}

struct PollResult {
    messages: Vec<ParsedMessage>,
    uidvalidity: u32,
    /// `Some(uid)` when UIDVALIDITY changed (or first run): the caller should
    /// persist this as the new `last_uid` without firing runs for the
    /// existing mailbox contents.
    rebaseline_uid: Option<u32>,
}

struct ParsedMessage {
    uid: u32,
    subject: String,
    from: String,
    to: Vec<String>,
    date: Option<String>,
    body_text: Option<String>,
    body_html: Option<String>,
    headers: Map<String, Value>,
}

/// Synchronous IMAP fetch. Run inside `spawn_blocking`.
#[allow(clippy::too_many_arguments)]
fn fetch_new_messages(
    host: &str,
    port: u16,
    tls: bool,
    username: &str,
    password: &str,
    folder: &str,
    last_uid: u32,
    last_uidvalidity: u32,
) -> Result<PollResult> {
    if !tls {
        anyhow::bail!("plaintext IMAP not supported — set tls: true (future option: STARTTLS)");
    }
    let tls_connector = native_tls::TlsConnector::builder()
        .build()
        .context("build TLS connector")?;
    let client = imap::connect((host, port), host, &tls_connector)
        .with_context(|| format!("imap connect {host}:{port}"))?;

    let mut session = client
        .login(username, password)
        .map_err(|(e, _c)| anyhow::anyhow!("imap login failed: {e}"))?;

    let mailbox = session
        .select(folder)
        .with_context(|| format!("select folder {folder}"))?;
    let uidvalidity = mailbox.uid_validity.unwrap_or(0);

    // UIDVALIDITY change → re-baseline: treat current MAX(UID) as "seen" and
    // don't deliver anything from the existing mailbox. Messages already
    // present when we first connect are not workflow runs.
    if uidvalidity != last_uidvalidity || last_uid == 0 {
        let all = session.uid_search("ALL").context("uid_search ALL")?;
        let rebaseline = all.iter().copied().max().unwrap_or(0);
        session.logout().ok();
        return Ok(PollResult {
            messages: Vec::new(),
            uidvalidity,
            rebaseline_uid: Some(rebaseline),
        });
    }

    let query = format!("{}:*", last_uid + 1);
    let uids = session
        .uid_search(&query)
        .with_context(|| format!("uid_search {query}"))?;

    let mut messages = Vec::with_capacity(uids.len());
    for uid in uids {
        if uid <= last_uid {
            continue;
        }
        let fetch = session
            .uid_fetch(uid.to_string(), "BODY[]")
            .with_context(|| format!("uid_fetch {uid}"))?;
        for msg in fetch.iter() {
            if let Some(body) = msg.body() {
                if let Some(parsed) = parse_rfc822(uid, body) {
                    messages.push(parsed);
                }
            }
        }
    }

    session.logout().ok();
    Ok(PollResult {
        messages,
        uidvalidity,
        rebaseline_uid: None,
    })
}

fn parse_rfc822(uid: u32, raw: &[u8]) -> Option<ParsedMessage> {
    let msg = MessageParser::default().parse(raw)?;

    let subject = msg.subject().unwrap_or("").to_string();
    let from = msg
        .from()
        .and_then(|a| a.first())
        .and_then(|addr| addr.address().map(String::from))
        .unwrap_or_default();
    let to: Vec<String> = msg
        .to()
        .map(|addrs| {
            addrs
                .iter()
                .filter_map(|a| a.address().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    let date = msg.date().map(|d| d.to_rfc3339());
    let body_text = msg.body_text(0).map(|s| s.into_owned());
    let body_html = msg.body_html(0).map(|s| s.into_owned());

    let mut headers = Map::new();
    for header in msg.headers() {
        // Keep only the first occurrence of each header name and skip the
        // heavy ones that already have dedicated fields.
        let key = header.name().to_string();
        if headers.contains_key(&key) {
            continue;
        }
        if matches!(
            key.to_ascii_lowercase().as_str(),
            "subject" | "from" | "to" | "date"
        ) {
            continue;
        }
        let value = header
            .value()
            .as_text()
            .map(|s| s.to_string())
            .unwrap_or_default();
        headers.insert(key, Value::String(value));
    }

    Some(ParsedMessage {
        uid,
        subject,
        from,
        to,
        date,
        body_text,
        body_html,
        headers,
    })
}

async fn fire_run(
    state: &AppState,
    workflow_id: Uuid,
    node_id: &str,
    msg: &ParsedMessage,
) -> Result<()> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT dag_json FROM workflows WHERE id = ? AND enabled = 1")
            .bind(workflow_id.to_string())
            .fetch_optional(&state.db)
            .await?;
    let Some((dag_json,)) = row else {
        anyhow::bail!("workflow not found or disabled");
    };
    let wf: Workflow = serde_json::from_str(&dag_json).context("parse dag_json")?;

    let input = json!({
        "event": "mail",
        "uid": msg.uid,
        "subject": msg.subject,
        "from": msg.from,
        "to": msg.to,
        "date": msg.date,
        "body_text": msg.body_text,
        "body_html": msg.body_html,
        "headers": Value::Object(msg.headers.clone()),
        "trigger_node_id": node_id,
        "fired_at": now_rfc3339(),
    });

    runs::start_run(state, wf, input, "mail")
        .await
        .context("start_run")?;
    Ok(())
}

// ─── state persistence ────────────────────────────────────────────────────

async fn load_state(
    db: &sqlx::SqlitePool,
    workflow_id: Uuid,
    node_id: &str,
    folder: &str,
) -> Result<(u32, u32)> {
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT last_uid, uidvalidity FROM mail_trigger_state \
         WHERE workflow_id = ? AND node_id = ? AND folder = ?",
    )
    .bind(workflow_id.to_string())
    .bind(node_id)
    .bind(folder)
    .fetch_optional(db)
    .await?;
    Ok(match row {
        Some((u, v)) => (u as u32, v as u32),
        None => (0, 0),
    })
}

async fn save_state(
    db: &sqlx::SqlitePool,
    workflow_id: Uuid,
    node_id: &str,
    folder: &str,
    last_uid: u32,
    uidvalidity: u32,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO mail_trigger_state (workflow_id, node_id, folder, last_uid, uidvalidity, updated_at) \
         VALUES (?, ?, ?, ?, ?, ?) \
         ON CONFLICT(workflow_id, node_id, folder) DO UPDATE SET \
           last_uid = excluded.last_uid, \
           uidvalidity = excluded.uidvalidity, \
           updated_at = excluded.updated_at",
    )
    .bind(workflow_id.to_string())
    .bind(node_id)
    .bind(folder)
    .bind(last_uid as i64)
    .bind(uidvalidity as i64)
    .bind(now_rfc3339())
    .execute(db)
    .await?;
    Ok(())
}
