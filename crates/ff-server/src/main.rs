// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Fortress Flow — single-binary server.
//!
//! Binds strictly to 127.0.0.1:27489. No auth. SQLite state in
//! `~/.fortress-flow/data.db` (XDG data dir). Frontend embedded via rust-embed.

use anyhow::{Context, Result};
use axum::{Extension, Router};
use std::{net::SocketAddr, sync::Arc};

mod api;
mod credentials;
mod db;
mod embed;
mod examples;
mod file_watcher;
mod mail_poller;
mod runs;
mod scheduler;

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:27489";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,ff_server=debug".into()),
        )
        .init();

    let (db, db_path) = db::init().await.context("init database")?;

    let key_path = credentials::resolve_key_path(&db_path);
    let credentials_store = credentials::CredentialStore::open(db.clone(), &key_path)
        .await
        .context("open credential store")?;

    let ollama = ff_ollama::OllamaClient::default();
    let state = api::AppState {
        db: db.clone(),
        ollama: ollama.clone(),
        node_registry: Arc::new(ff_nodes::default_registry(
            ollama,
            db,
            credentials_store.clone(),
        )),
        runs: runs::RunRegistry::default(),
        approvals: Arc::new(ff_core::ApprovalRegistry::new()),
        credentials: credentials_store,
    };

    let scheduler = scheduler::Scheduler::start()
        .await
        .context("start scheduler")?;
    scheduler
        .sync(state.clone())
        .await
        .context("initial scheduler sync")?;

    let file_watcher = file_watcher::FileWatcher::new();
    file_watcher
        .sync(state.clone())
        .await
        .context("initial file-watcher sync")?;

    let mail_poller = mail_poller::MailPoller::new();
    mail_poller
        .sync(state.clone())
        .await
        .context("initial mail-poller sync")?;

    let app = Router::new()
        .merge(api::router(state.clone()))
        .layer(Extension(scheduler))
        .layer(Extension(file_watcher))
        .layer(Extension(mail_poller))
        .fallback(embed::handler);

    let bind =
        std::env::var("FORTRESS_FLOW_BIND").unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_string());
    let addr: SocketAddr = bind.parse().with_context(|| format!("parse {bind}"))?;
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind {addr}"))?;

    tracing::info!(
        "fortress-flow listening on http://{addr} (nodes: {})",
        state.node_registry.kinds().collect::<Vec<_>>().join(", ")
    );

    axum::serve(listener, app).await?;
    Ok(())
}
