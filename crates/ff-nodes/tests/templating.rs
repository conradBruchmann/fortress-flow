// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Integration tests for input-templating in real node implementations.
//!
//! Calls the actual `log` node — the simplest node with a templated field —
//! end-to-end, verifying that:
//!   - A literal message without `{{` passes through unchanged.
//!   - A placeholder resolves against the upstream input.
//!   - A reference to an unknown variable fails with `ExecutionFailed` (strict
//!     undefined, not a silent empty string).

use ff_core::{ApprovalRegistry, Node, NodeError, RunCtx, RunEvent};
use ff_nodes::log::LogNode;
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

fn make_ctx() -> (RunCtx, mpsc::UnboundedReceiver<RunEvent>) {
    let (tx, rx) = mpsc::unbounded_channel::<RunEvent>();
    let ctx = RunCtx {
        run_id: Uuid::new_v4(),
        node_id: "test_node".into(),
        events: tx,
        cancel: CancellationToken::new(),
        approvals: Arc::new(ApprovalRegistry::new()),
    };
    (ctx, rx)
}

fn rendered_log_message(events: Vec<RunEvent>) -> Option<String> {
    events.into_iter().find_map(|ev| match ev {
        RunEvent::Log { message, .. } => Some(message),
        _ => None,
    })
}

#[tokio::test]
async fn log_passes_literal_message_unchanged() {
    let (ctx, mut rx) = make_ctx();
    let node = LogNode;
    let cfg = json!({"message": "hello world"});
    let out = node.execute(&cfg, Value::Null, &ctx).await.unwrap();
    assert_eq!(out, Value::Null);

    drop(ctx);
    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }
    assert_eq!(rendered_log_message(events).as_deref(), Some("hello world"));
}

#[tokio::test]
async fn log_renders_placeholder_from_upstream() {
    let (ctx, mut rx) = make_ctx();
    let node = LogNode;
    let cfg = json!({"message": "status={{ status }}"});
    let input = json!({"status": 200});
    let _ = node.execute(&cfg, input, &ctx).await.unwrap();

    drop(ctx);
    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }
    assert_eq!(rendered_log_message(events).as_deref(), Some("status=200"));
}

#[tokio::test]
async fn log_fails_loudly_on_unknown_variable() {
    let (ctx, _rx) = make_ctx();
    let node = LogNode;
    let cfg = json!({"message": "oops {{ missing }}"});
    let err = node
        .execute(&cfg, json!({}), &ctx)
        .await
        .expect_err("strict undefined must error");
    assert!(
        matches!(err, NodeError::ExecutionFailed(_)),
        "unexpected error variant: {err:?}"
    );
}

#[tokio::test]
async fn log_renders_nested_inputs_path() {
    let (ctx, mut rx) = make_ctx();
    let node = LogNode;
    let cfg = json!({"message": "got {{ inputs.fetch.body_json.id }}"});
    let input = json!({"inputs": {"fetch": {"body_json": {"id": 42}}}});
    let _ = node.execute(&cfg, input, &ctx).await.unwrap();

    drop(ctx);
    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }
    assert_eq!(rendered_log_message(events).as_deref(), Some("got 42"));
}
