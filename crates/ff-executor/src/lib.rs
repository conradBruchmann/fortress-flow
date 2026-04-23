// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! ff-executor — DAG runtime (wavefront algorithm).
//!
//! Per wave all nodes with `in_degree` 0 run in parallel via a `JoinSet`.
//! A node failure only skips that node's successors. Cancellation via
//! `CancellationToken`.
//!
//! Conditional branching: each [`Edge`](ff_core::Edge) may carry a
//! `branch: Some("true"|"false")`. After a node succeeds, its outgoing
//! edges are resolved — `Active` when the branch matches `output.result`,
//! `Skipped` otherwise. A successor becomes ready when every incoming edge
//! is resolved *and* at least one is `Active`. If all incoming edges are
//! skipped or failed, the successor is itself emitted as `NodeSkipped`.
//! Edges without a `branch` annotation are always active (back-compat).

use ff_core::{
    now_rfc3339, ApprovalRegistry, Edge, EventTx, NodeId, NodeRegistry, NodeSpec, RunEvent,
    RunStatus, Workflow,
};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use thiserror::Error;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ExecutorError {
    #[error("unknown node kind: {0}")]
    UnknownKind(String),
    #[error("edge references unknown node: {0}")]
    UnknownNodeInEdge(String),
    #[error("duplicate node id: {0}")]
    DuplicateNodeId(String),
    #[error("cycle detected — {0} nodes unreachable")]
    Cycle(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeState {
    Pending,
    Active,
    Skipped,
    Failed,
}

pub async fn execute(
    workflow: &Workflow,
    input: Value,
    run_id: Uuid,
    registry: Arc<NodeRegistry>,
    approvals: Arc<ApprovalRegistry>,
    events: EventTx,
    cancel: CancellationToken,
) -> RunStatus {
    events
        .send(RunEvent::RunStarted {
            run_id,
            ts: now_rfc3339(),
        })
        .ok();

    let (status, output) = match run_inner(
        workflow, input, run_id, registry, approvals, &events, cancel,
    )
    .await
    {
        Ok(out) => out,
        Err(e) => {
            events
                .send(RunEvent::NodeFailed {
                    run_id,
                    node_id: String::from("_executor"),
                    error: e.to_string(),
                    ts: now_rfc3339(),
                })
                .ok();
            (RunStatus::Failed, Value::Null)
        }
    };

    events
        .send(RunEvent::RunFinished {
            run_id,
            status,
            output,
            ts: now_rfc3339(),
        })
        .ok();
    status
}

async fn run_inner(
    workflow: &Workflow,
    workflow_input: Value,
    run_id: Uuid,
    registry: Arc<NodeRegistry>,
    approvals: Arc<ApprovalRegistry>,
    events: &EventTx,
    cancel: CancellationToken,
) -> Result<(RunStatus, Value), ExecutorError> {
    // Specs & edges indexed for fast lookup. Validate.
    let mut specs: HashMap<NodeId, NodeSpec> = HashMap::with_capacity(workflow.nodes.len());
    for n in &workflow.nodes {
        if specs.insert(n.id.clone(), n.clone()).is_some() {
            return Err(ExecutorError::DuplicateNodeId(n.id.clone()));
        }
        if registry.get(&n.kind).is_none() {
            return Err(ExecutorError::UnknownKind(n.kind.clone()));
        }
    }

    let mut in_degree: HashMap<NodeId, usize> =
        workflow.nodes.iter().map(|n| (n.id.clone(), 0)).collect();
    let mut outgoing: HashMap<NodeId, Vec<Edge>> = HashMap::new();
    let mut incoming: HashMap<NodeId, Vec<Edge>> = HashMap::new();
    let mut edge_states: HashMap<(NodeId, NodeId), EdgeState> = HashMap::new();

    for e in &workflow.edges {
        if !specs.contains_key(&e.from) {
            return Err(ExecutorError::UnknownNodeInEdge(e.from.clone()));
        }
        if !specs.contains_key(&e.to) {
            return Err(ExecutorError::UnknownNodeInEdge(e.to.clone()));
        }
        *in_degree.get_mut(&e.to).unwrap() += 1;
        outgoing.entry(e.from.clone()).or_default().push(e.clone());
        incoming.entry(e.to.clone()).or_default().push(e.clone());
        edge_states.insert((e.from.clone(), e.to.clone()), EdgeState::Pending);
    }

    let mut outputs: HashMap<NodeId, Value> = HashMap::new();
    let mut failed_ids: HashSet<NodeId> = HashSet::new();
    let mut skipped_ids: HashSet<NodeId> = HashSet::new();
    let mut ready: Vec<NodeId> = in_degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| id.clone())
        .collect();

    let mut cancelled = false;

    while !ready.is_empty() {
        if cancel.is_cancelled() {
            cancelled = true;
            break;
        }

        let mut set: JoinSet<(NodeId, Result<Value, ff_core::NodeError>)> = JoinSet::new();
        for node_id in ready.drain(..) {
            let spec = specs.get(&node_id).expect("spec exists").clone();
            let node = registry.get(&spec.kind).expect("kind validated");
            let node_input =
                build_input(&node_id, &incoming, &edge_states, &outputs, &workflow_input);
            let ctx = ff_core::RunCtx {
                run_id,
                node_id: node_id.clone(),
                events: events.clone(),
                cancel: cancel.clone(),
                approvals: approvals.clone(),
            };

            events
                .send(RunEvent::NodeStarted {
                    run_id,
                    node_id: node_id.clone(),
                    kind: spec.kind.clone(),
                    ts: now_rfc3339(),
                })
                .ok();

            set.spawn(async move {
                let res = node.execute(&spec.config, node_input, &ctx).await;
                (node_id, res)
            });
        }

        while let Some(joined) = set.join_next().await {
            match joined {
                Ok((node_id, Ok(out))) => {
                    events
                        .send(RunEvent::NodeSucceeded {
                            run_id,
                            node_id: node_id.clone(),
                            output: out.clone(),
                            ts: now_rfc3339(),
                        })
                        .ok();
                    outputs.insert(node_id.clone(), out.clone());
                    resolve_outgoing(
                        &node_id,
                        Some(&out),
                        &outgoing,
                        &incoming,
                        &mut edge_states,
                        &mut in_degree,
                        &mut ready,
                        &mut skipped_ids,
                        run_id,
                        events,
                    );
                }
                Ok((node_id, Err(e))) => {
                    // NodeError::Cancelled is propagated as run-level
                    // cancellation, not as a node failure.
                    let is_cancelled = matches!(e, ff_core::NodeError::Cancelled);
                    if is_cancelled {
                        cancelled = true;
                    } else {
                        failed_ids.insert(node_id.clone());
                    }
                    events
                        .send(RunEvent::NodeFailed {
                            run_id,
                            node_id: node_id.clone(),
                            error: e.to_string(),
                            ts: now_rfc3339(),
                        })
                        .ok();
                    if !is_cancelled {
                        resolve_outgoing(
                            &node_id,
                            None,
                            &outgoing,
                            &incoming,
                            &mut edge_states,
                            &mut in_degree,
                            &mut ready,
                            &mut skipped_ids,
                            run_id,
                            events,
                        );
                    }
                }
                Err(join_err) => {
                    failed_ids.insert(String::from("_panicked"));
                    tracing::error!(error = %join_err, "node task panicked");
                    events
                        .send(RunEvent::NodeFailed {
                            run_id,
                            node_id: String::from("_panicked"),
                            error: join_err.to_string(),
                            ts: now_rfc3339(),
                        })
                        .ok();
                }
            }
        }
    }

    // Catch nodes that neither ran, failed, nor were eagerly skipped — e.g.
    // cycles or islands disconnected from any trigger.
    for node in &workflow.nodes {
        if outputs.contains_key(&node.id)
            || failed_ids.contains(&node.id)
            || skipped_ids.contains(&node.id)
        {
            continue;
        }
        let blockers: Vec<String> = incoming
            .get(&node.id)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .filter(|e| !outputs.contains_key(&e.from))
            .map(|e| e.from.clone())
            .collect();
        let reason = if blockers.is_empty() {
            "unreachable (cycle or orphan)".to_string()
        } else {
            format!("blocked by upstream: {}", blockers.join(", "))
        };
        events
            .send(RunEvent::NodeSkipped {
                run_id,
                node_id: node.id.clone(),
                reason,
                ts: now_rfc3339(),
            })
            .ok();
    }

    let leaf_output = merge_leaf_outputs(workflow, &outgoing, &outputs);

    let failed = !failed_ids.is_empty();
    let run_status = if cancelled {
        RunStatus::Cancelled
    } else if failed {
        RunStatus::Failed
    } else if outputs.len() + skipped_ids.len() < workflow.nodes.len() {
        // Something went unreachable (cycle / orphan) — flag as failure so the
        // user sees it, even though no single node failed.
        RunStatus::Failed
    } else {
        RunStatus::Succeeded
    };

    Ok((run_status, leaf_output))
}

/// Resolves all outgoing edges of a just-finished node. `output` is `Some`
/// on success (used to evaluate `branch`) and `None` on failure (all
/// outgoing edges become `Failed`). Newly unblocked successors are pushed
/// onto `ready` if any of their incoming edges are `Active`; otherwise an
/// immediate `NodeSkipped` is emitted.
#[allow(clippy::too_many_arguments)]
fn resolve_outgoing(
    node_id: &NodeId,
    output: Option<&Value>,
    outgoing: &HashMap<NodeId, Vec<Edge>>,
    incoming: &HashMap<NodeId, Vec<Edge>>,
    edge_states: &mut HashMap<(NodeId, NodeId), EdgeState>,
    in_degree: &mut HashMap<NodeId, usize>,
    ready: &mut Vec<NodeId>,
    skipped_ids: &mut HashSet<NodeId>,
    run_id: Uuid,
    events: &EventTx,
) {
    let edges = match outgoing.get(node_id) {
        Some(v) => v.clone(),
        None => return,
    };
    for edge in &edges {
        let new_state = match (output, edge.branch.as_deref()) {
            (None, _) => EdgeState::Failed,
            (Some(_), None) => EdgeState::Active,
            (Some(out), Some(branch)) => {
                if matches_branch(out, branch) {
                    EdgeState::Active
                } else {
                    EdgeState::Skipped
                }
            }
        };
        edge_states.insert((edge.from.clone(), edge.to.clone()), new_state);
        if let Some(d) = in_degree.get_mut(&edge.to) {
            *d = d.saturating_sub(1);
            if *d == 0 {
                maybe_dispatch(
                    &edge.to,
                    incoming,
                    edge_states,
                    ready,
                    skipped_ids,
                    run_id,
                    events,
                );
            }
        }
    }
}

/// A successor runs only when **every** incoming edge is `Active`. If any
/// incoming edge is `Skipped` (branch not taken) or `Failed` (upstream
/// error), the successor is skipped with a reason naming the cause. This
/// is the AND semantics: each edge is a gate, all must open. Makes
/// conditional branching predictable — a node behind `if:true` truly only
/// runs on that branch, even if the node also has unconditional incoming.
fn maybe_dispatch(
    target: &NodeId,
    incoming: &HashMap<NodeId, Vec<Edge>>,
    edge_states: &HashMap<(NodeId, NodeId), EdgeState>,
    ready: &mut Vec<NodeId>,
    skipped_ids: &mut HashSet<NodeId>,
    run_id: Uuid,
    events: &EventTx,
) {
    let edges = incoming.get(target).map(|v| v.as_slice()).unwrap_or(&[]);
    let mut skipped_from: Vec<String> = Vec::new();
    let mut failed_from: Vec<String> = Vec::new();
    for e in edges {
        match edge_states.get(&(e.from.clone(), e.to.clone())).copied() {
            Some(EdgeState::Active) => {}
            Some(EdgeState::Skipped) => skipped_from.push(e.from.clone()),
            Some(EdgeState::Failed) => failed_from.push(e.from.clone()),
            _ => {}
        }
    }
    if skipped_from.is_empty() && failed_from.is_empty() {
        ready.push(target.clone());
    } else {
        let reason = if !failed_from.is_empty() {
            format!("blocked by upstream: {}", failed_from.join(", "))
        } else {
            format!("branch not taken (upstream: {})", skipped_from.join(", "))
        };
        skipped_ids.insert(target.clone());
        events
            .send(RunEvent::NodeSkipped {
                run_id,
                node_id: target.clone(),
                reason,
                ts: now_rfc3339(),
            })
            .ok();
    }
}

fn matches_branch(output: &Value, branch: &str) -> bool {
    let result = output
        .get("result")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    match branch {
        "true" => result,
        "false" => !result,
        _ => false,
    }
}

fn merge_leaf_outputs(
    workflow: &Workflow,
    outgoing: &HashMap<NodeId, Vec<Edge>>,
    outputs: &HashMap<NodeId, Value>,
) -> Value {
    let mut leaves = Map::new();
    for node in &workflow.nodes {
        let has_successors = outgoing.get(&node.id).is_some_and(|s| !s.is_empty());
        if has_successors {
            continue;
        }
        if let Some(out) = outputs.get(&node.id) {
            leaves.insert(node.id.clone(), out.clone());
        }
    }
    Value::Object(leaves)
}

fn build_input(
    node_id: &str,
    incoming: &HashMap<NodeId, Vec<Edge>>,
    edge_states: &HashMap<(NodeId, NodeId), EdgeState>,
    outputs: &HashMap<NodeId, Value>,
    workflow_input: &Value,
) -> Value {
    let edges = match incoming.get(node_id) {
        Some(v) => v.as_slice(),
        None => &[],
    };
    if edges.is_empty() {
        return workflow_input.clone();
    }
    let mut map = Map::new();
    for e in edges {
        if edge_states.get(&(e.from.clone(), e.to.clone())).copied() == Some(EdgeState::Active) {
            if let Some(v) = outputs.get(&e.from) {
                map.insert(e.from.clone(), v.clone());
            }
        }
    }
    json!({ "inputs": Value::Object(map) })
}
