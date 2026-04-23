// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! ff-nodes — concrete node implementations.

use ff_core::{CredentialResolver, NodeRegistry};
use ff_ollama::OllamaClient;
use sqlx::SqlitePool;
use std::sync::Arc;

pub mod cond;
pub mod cron;
pub mod embed;
pub mod filewatch;
pub mod http;
pub mod imap_fetch;
pub mod llm;
pub mod log;
pub mod mail;
pub mod manual;
pub mod shell;
pub mod template;
pub mod transform;
pub mod vector;
pub mod webhook;

/// Builds the default [`NodeRegistry`] with every built-in node preregistered.
///
/// Shared runtime resources — the `OllamaClient`, the `SqlitePool`, and the
/// credential resolver — are injected here once and cloned into the nodes
/// that need them. The result: one HTTP client pool, one DB pool, and one
/// credential store across every node instance in the process.
///
/// The registry is built once at startup and handed to the executor via
/// `Arc<NodeRegistry>`. Extending the catalog is as simple as registering
/// more `Node` impls before returning.
///
/// # Example
///
/// ```no_run
/// # use std::sync::Arc;
/// # use ff_nodes::default_registry;
/// # use ff_ollama::OllamaClient;
/// # async fn demo(
/// #     db: sqlx::SqlitePool,
/// #     credentials: Arc<dyn ff_core::CredentialResolver>,
/// # ) {
/// let ollama = OllamaClient::default();
/// let registry = default_registry(ollama, db, credentials);
/// assert!(registry.get("trigger.manual").is_some());
/// assert!(registry.get("http.request").is_some());
/// # }
/// ```
pub fn default_registry(
    ollama: OllamaClient,
    db: SqlitePool,
    credentials: Arc<dyn CredentialResolver>,
) -> NodeRegistry {
    let mut r = NodeRegistry::new();
    r.register(manual::ManualTriggerNode);
    r.register(cond::IfNode);
    r.register(cron::CronTriggerNode);
    r.register(webhook::WebhookTriggerNode);
    r.register(filewatch::FilewatchTriggerNode);
    r.register(mail::MailTriggerNode);
    r.register(log::LogNode);
    r.register(http::HttpRequestNode {
        credentials: credentials.clone(),
    });
    r.register(imap_fetch::ImapFetchNode {
        credentials: credentials.clone(),
    });
    r.register(shell::ShellExecNode);
    r.register(transform::TransformNode);
    r.register(template::TemplateNode);
    r.register(llm::LlmCallNode {
        client: ollama.clone(),
    });
    r.register(llm::LlmStreamNode {
        client: ollama.clone(),
    });
    r.register(embed::LlmEmbedNode { client: ollama });
    r.register(vector::VectorUpsertNode { pool: db.clone() });
    r.register(vector::VectorQueryNode { pool: db });
    r
}
