// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! `trigger.mail` — fired by the server's IMAP poller when new messages
//! arrive in the watched folder. Like the other trigger nodes, this one
//! is a declarative placeholder: it validates its config at registration
//! time and passes its input (the parsed message envelope + body) through
//! to the downstream DAG unchanged.
//!
//! The server-side `mail_poller` is the actual worker — it polls the
//! configured IMAP account at `poll_interval_secs`, searches for messages
//! with a UID greater than the last seen one, and fires `start_run` per
//! new message with input shaped like:
//!
//! ```json
//! {
//!   "event": "mail",
//!   "uid": 12345,
//!   "subject": "...",
//!   "from": "alice@example.com",
//!   "to": ["bob@example.com"],
//!   "date": "2026-04-19T12:34:56+00:00",
//!   "body_text": "...",
//!   "body_html": "...",
//!   "headers": { "X-Mailer": "…" },
//!   "trigger_node_id": "inbox_watch",
//!   "fired_at": "2026-04-19T12:34:57+00:00"
//! }
//! ```

use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};

pub struct MailTriggerNode;

#[derive(Deserialize)]
struct MailCfg {
    #[allow(dead_code)]
    host: String,
    #[serde(default = "default_port")]
    #[allow(dead_code)]
    port: u16,
    #[allow(dead_code)]
    credential: String,
    #[serde(default = "default_folder")]
    #[allow(dead_code)]
    folder: String,
    #[serde(default = "default_poll")]
    #[allow(dead_code)]
    poll_interval_secs: u64,
    #[serde(default = "default_tls")]
    #[allow(dead_code)]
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

#[async_trait]
impl Node for MailTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.mail"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Mail Trigger (IMAP poll)",
            "description": "Fires the workflow for each new message delivered to an IMAP folder. Uses stored Basic credentials (username + password) for login. The server tracks the highest-seen UID per (workflow, node) in the database, so messages are delivered exactly once across restarts.",
            "properties": {
                "host": {
                    "type": "string",
                    "description": "IMAP server hostname, e.g. `imap.fastmail.com`, `imap.gmail.com`, `outlook.office365.com`."
                },
                "port": {
                    "type": "integer", "minimum": 1, "maximum": 65535, "default": 993,
                    "description": "IMAP port. 993 for implicit TLS (default), 143 for STARTTLS / cleartext (test servers only)."
                },
                "credential": {
                    "type": "string",
                    "description": "Name of a Basic credential (username + password) stored in the credential manager.",
                    "x-ff-widget": "credential"
                },
                "folder": {
                    "type": "string", "default": "INBOX",
                    "description": "Mailbox folder to watch. Default INBOX."
                },
                "poll_interval_secs": {
                    "type": "integer", "minimum": 30, "maximum": 3600, "default": 120,
                    "description": "How often to poll the server for new messages. Most IMAP hosts tolerate 60-120s polls; be careful with free providers that rate-limit."
                },
                "tls": {
                    "type": "boolean", "default": true,
                    "description": "Use TLS (recommended). Disable only for a local test server."
                }
            },
            "required": ["host", "credential"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        // Validate shape. Server-side poller does the actual IMAP work.
        let _cfg: MailCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        Ok(input)
    }
}
