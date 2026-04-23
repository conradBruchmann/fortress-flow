// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! `imap.fetch` — action node that reads messages from an IMAP mailbox.
//!
//! Complement to `trigger.mail` (which fires per new message). This node
//! runs inside a workflow and returns a batch — good for cron-driven
//! digests („every morning at 07:00, fetch messages from boss@… of the
//! last 24 hours and summarize them") or on-demand searches.
//!
//! Output shape:
//! ```json
//! {
//!   "count": 3,
//!   "messages": [
//!     {
//!       "uid": 42,
//!       "subject": "…",
//!       "from": "alice@example.com",
//!       "to": ["bob@example.com"],
//!       "date": "2026-04-18T08:12:00+00:00",
//!       "body_text": "…",
//!       "body_html": "…",
//!       "headers": { "X-Mailer": "…" }
//!     }
//!   ]
//! }
//! ```
//!
//! Network + auth happen inside `spawn_blocking`; the sync `imap` crate is
//! battle-tested, the tokio runtime stays unblocked.

use async_trait::async_trait;
use ff_core::{AuthData, CredentialResolver, Node, NodeError, RunCtx};
use mail_parser::MessageParser;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;
use time::{format_description::FormatItem, macros::format_description, OffsetDateTime};

pub struct ImapFetchNode {
    pub credentials: Arc<dyn CredentialResolver>,
}

#[derive(Deserialize)]
struct FetchCfg {
    host: String,
    #[serde(default = "default_port")]
    port: u16,
    credential: String,
    #[serde(default = "default_folder")]
    folder: String,
    #[serde(default = "default_tls")]
    tls: bool,
    /// RFC-3339 timestamp or relative shortcut `"<N>h"` / `"<N>d"`. Passed
    /// as IMAP `SINCE <dd-Mon-yyyy>`.
    #[serde(default)]
    since: Option<String>,
    /// Case-insensitive substring match against `From` header. IMAP-side filter.
    #[serde(default)]
    from: Option<String>,
    /// Cap number of messages returned. Default 50, hard max 500.
    #[serde(default = "default_limit")]
    limit: usize,
}

fn default_port() -> u16 {
    993
}
fn default_folder() -> String {
    "INBOX".into()
}
fn default_tls() -> bool {
    true
}
fn default_limit() -> usize {
    50
}

#[async_trait]
impl Node for ImapFetchNode {
    fn kind(&self) -> &'static str {
        "imap.fetch"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "IMAP Fetch (batch)",
            "description": "Reads messages from an IMAP folder and returns them as a batch. Use with a cron trigger for daily-digest workflows or on-demand searches. Unlike trigger.mail, this does NOT track UIDs — pass `since` to scope what counts as new.",
            "properties": {
                "host": { "type": "string", "description": "IMAP server hostname." },
                "port": { "type": "integer", "minimum": 1, "maximum": 65535, "default": 993 },
                "credential": {
                    "type": "string",
                    "description": "Name of a Basic credential (username + password).",
                    "x-ff-widget": "credential"
                },
                "folder": { "type": "string", "default": "INBOX" },
                "tls":    { "type": "boolean", "default": true },
                "since":  {
                    "type": "string",
                    "description": "RFC-3339 timestamp (2026-04-18T00:00:00Z) or relative shortcut: `24h`, `7d`. MiniJinja supported.",
                    "x-ff-widget": "jinja"
                },
                "from":   {
                    "type": "string",
                    "description": "Case-insensitive substring match against the From header (server-side filter).",
                    "x-ff-widget": "jinja"
                },
                "limit":  { "type": "integer", "minimum": 1, "maximum": 500, "default": 50 }
            },
            "required": ["host", "credential"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        // `since` / `from` go through MiniJinja so a cron-driven workflow can
        // template against upstream data (e.g. the trigger's fired_at).
        let rendered = ff_core::templating::render_value(config, &input)
            .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;
        let cfg: FetchCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let limit = cfg.limit.clamp(1, 500);

        let (username, password) = match self.credentials.resolve(&cfg.credential).await {
            Ok(AuthData::Basic { username, password }) => (username, password),
            Ok(_) => {
                return Err(NodeError::ExecutionFailed(format!(
                    "credential '{}' is not a Basic (username+password) profile",
                    cfg.credential
                )))
            }
            Err(e) => {
                return Err(NodeError::ExecutionFailed(format!(
                    "credential '{}': {e}",
                    cfg.credential
                )))
            }
        };

        let since_spec = cfg
            .since
            .as_deref()
            .map(parse_since)
            .transpose()
            .map_err(NodeError::InvalidConfig)?;

        ctx.log(
            "debug",
            format!(
                "imap.fetch {}@{}:{} folder={} since={:?} from={:?} limit={}",
                username, cfg.host, cfg.port, cfg.folder, since_spec, cfg.from, limit
            ),
        );

        let host = cfg.host.clone();
        let port = cfg.port;
        let tls = cfg.tls;
        let folder = cfg.folder.clone();
        let from_filter = cfg.from.clone();

        let messages = tokio::task::spawn_blocking(move || {
            fetch_batch(
                &host,
                port,
                tls,
                &username,
                &password,
                &folder,
                since_spec.as_deref(),
                from_filter.as_deref(),
                limit,
            )
        })
        .await
        .map_err(|e| NodeError::ExecutionFailed(format!("imap task panicked: {e}")))?
        .map_err(NodeError::ExecutionFailed)?;

        let out: Vec<Value> = messages.into_iter().map(message_to_json).collect();
        Ok(json!({ "count": out.len(), "messages": out }))
    }
}

// ─── IMAP work (sync, inside spawn_blocking) ───────────────────────────────

struct FetchedMessage {
    uid: u32,
    subject: String,
    from: String,
    to: Vec<String>,
    date: Option<String>,
    body_text: Option<String>,
    body_html: Option<String>,
    headers: Map<String, Value>,
}

fn message_to_json(m: FetchedMessage) -> Value {
    json!({
        "uid": m.uid,
        "subject": m.subject,
        "from": m.from,
        "to": m.to,
        "date": m.date,
        "body_text": m.body_text,
        "body_html": m.body_html,
        "headers": Value::Object(m.headers),
    })
}

#[allow(clippy::too_many_arguments)]
fn fetch_batch(
    host: &str,
    port: u16,
    tls: bool,
    username: &str,
    password: &str,
    folder: &str,
    since: Option<&str>,
    from: Option<&str>,
    limit: usize,
) -> Result<Vec<FetchedMessage>, String> {
    if !tls {
        return Err("plaintext IMAP not supported — set tls: true (STARTTLS planned)".into());
    }
    let tls_conn = native_tls::TlsConnector::builder()
        .build()
        .map_err(|e| format!("build TLS: {e}"))?;
    let client = imap::connect((host, port), host, &tls_conn)
        .map_err(|e| format!("imap connect {host}:{port}: {e}"))?;
    let mut session = client
        .login(username, password)
        .map_err(|(e, _)| format!("imap login: {e}"))?;

    session
        .select(folder)
        .map_err(|e| format!("select {folder}: {e}"))?;

    // Build the IMAP search query.
    let mut parts: Vec<String> = Vec::new();
    if let Some(s) = since {
        parts.push(format!("SINCE {s}"));
    }
    if let Some(f) = from {
        // Escape embedded quotes defensively.
        let safe = f.replace('"', "");
        parts.push(format!("FROM \"{safe}\""));
    }
    if parts.is_empty() {
        parts.push("ALL".into());
    }
    let query = parts.join(" ");

    let mut uids: Vec<u32> = session
        .uid_search(&query)
        .map_err(|e| format!("uid_search {query}: {e}"))?
        .into_iter()
        .collect();
    uids.sort_unstable();
    // Take the newest `limit` messages.
    if uids.len() > limit {
        let drop = uids.len() - limit;
        uids.drain(..drop);
    }

    let mut out = Vec::with_capacity(uids.len());
    for uid in uids {
        let fetch = session
            .uid_fetch(uid.to_string(), "BODY[]")
            .map_err(|e| format!("uid_fetch {uid}: {e}"))?;
        for msg in fetch.iter() {
            if let Some(body) = msg.body() {
                if let Some(parsed) = parse_rfc822(uid, body) {
                    out.push(parsed);
                }
            }
        }
    }

    session.logout().ok();
    Ok(out)
}

fn parse_rfc822(uid: u32, raw: &[u8]) -> Option<FetchedMessage> {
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

    Some(FetchedMessage {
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

// ─── `since` parsing ───────────────────────────────────────────────────────

const IMAP_DATE: &[FormatItem<'_>] = format_description!("[day]-[month repr:short]-[year]");

/// Accepts RFC-3339 (`2026-04-18T00:00:00Z`), plain date (`2026-04-18`), or
/// the relative shortcuts `Nh` / `Nd`. Returns an IMAP-formatted date string
/// (e.g. `18-Apr-2026`) for use in `SINCE`.
fn parse_since(raw: &str) -> Result<String, String> {
    let now = OffsetDateTime::now_utc();

    if let Some(hours) = raw.strip_suffix('h').and_then(|s| s.parse::<i64>().ok()) {
        let t = now - time::Duration::hours(hours);
        return t
            .format(IMAP_DATE)
            .map_err(|e| format!("format since: {e}"));
    }
    if let Some(days) = raw.strip_suffix('d').and_then(|s| s.parse::<i64>().ok()) {
        let t = now - time::Duration::days(days);
        return t
            .format(IMAP_DATE)
            .map_err(|e| format!("format since: {e}"));
    }

    // Try RFC-3339.
    if let Ok(t) = OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339) {
        return t
            .format(IMAP_DATE)
            .map_err(|e| format!("format since: {e}"));
    }

    // Plain YYYY-MM-DD.
    let ymd = format_description!("[year]-[month]-[day]");
    if let Ok(d) = time::Date::parse(raw, ymd) {
        return d
            .format(IMAP_DATE)
            .map_err(|e| format!("format since: {e}"));
    }

    Err(format!(
        "unrecognized `since` value `{raw}` — expected RFC-3339, YYYY-MM-DD, `24h`, or `7d`"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_hours_shortcut() {
        let out = parse_since("24h").unwrap();
        // Format is "DD-Mon-YYYY" e.g. "18-Apr-2026".
        assert!(out.len() == 11);
        assert!(out.contains('-'));
    }

    #[test]
    fn since_days_shortcut() {
        let out = parse_since("7d").unwrap();
        assert!(out.len() == 11);
    }

    #[test]
    fn since_rfc3339() {
        let out = parse_since("2026-04-18T00:00:00Z").unwrap();
        assert_eq!(out, "18-Apr-2026");
    }

    #[test]
    fn since_plain_date() {
        let out = parse_since("2026-04-18").unwrap();
        assert_eq!(out, "18-Apr-2026");
    }

    #[test]
    fn since_invalid() {
        assert!(parse_since("yesterday").is_err());
    }
}
