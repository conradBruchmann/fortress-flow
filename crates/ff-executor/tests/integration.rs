//! Integration tests for the DAG executor.
//!
//! Covers the core invariants that both launch quality and future refactors
//! depend on: wave-by-wave execution, fan-out, NodeSkipped propagation on
//! upstream failure, cancellation, approval flow, merged leaf outputs, and
//! cycle handling. Uses in-process mock nodes — no network, no DB, no Ollama.

use async_trait::async_trait;
use ff_core::{
    ApprovalDecision, ApprovalRegistry, Edge, Node, NodeError, NodeRegistry, NodeSpec, RunCtx,
    RunEvent, RunStatus, Workflow,
};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

// ─── Mock nodes ────────────────────────────────────────────────────────────

struct PassthroughNode;
#[async_trait]
impl Node for PassthroughNode {
    fn kind(&self) -> &'static str {
        "mock.passthrough"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, _cfg: &Value, input: Value, _ctx: &RunCtx) -> Result<Value, NodeError> {
        Ok(input)
    }
}

/// Returns `cfg.value` regardless of input — lets us assert specific outputs.
struct ConstNode;
#[async_trait]
impl Node for ConstNode {
    fn kind(&self) -> &'static str {
        "mock.const"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, cfg: &Value, _input: Value, _ctx: &RunCtx) -> Result<Value, NodeError> {
        Ok(cfg.get("value").cloned().unwrap_or(Value::Null))
    }
}

/// Always errors with `cfg.error` (default "mock failure").
struct FailNode;
#[async_trait]
impl Node for FailNode {
    fn kind(&self) -> &'static str {
        "mock.fail"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, cfg: &Value, _input: Value, _ctx: &RunCtx) -> Result<Value, NodeError> {
        let msg = cfg
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("mock failure");
        Err(NodeError::ExecutionFailed(msg.to_string()))
    }
}

/// Sleeps `cfg.ms` ms, cancellable via `ctx.cancel`.
struct DelayNode;
#[async_trait]
impl Node for DelayNode {
    fn kind(&self) -> &'static str {
        "mock.delay"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, cfg: &Value, input: Value, ctx: &RunCtx) -> Result<Value, NodeError> {
        let ms = cfg.get("ms").and_then(Value::as_u64).unwrap_or(100);
        tokio::select! {
            _ = ctx.cancel.cancelled() => Err(NodeError::Cancelled),
            _ = tokio::time::sleep(Duration::from_millis(ms)) => Ok(input),
        }
    }
}

/// Calls `ctx.await_approval` and maps the decision into the output.
struct ApprovalNode;
#[async_trait]
impl Node for ApprovalNode {
    fn kind(&self) -> &'static str {
        "mock.approval"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, _cfg: &Value, _input: Value, ctx: &RunCtx) -> Result<Value, NodeError> {
        let decision = ctx.await_approval("test-cmd", "mock approval").await?;
        match decision {
            ApprovalDecision::Run => Ok(json!({"decided": "run"})),
            ApprovalDecision::Skip => Ok(json!({"decided": "skip"})),
            ApprovalDecision::Abort => Err(NodeError::ExecutionFailed("user aborted".into())),
        }
    }
}

fn mock_registry() -> Arc<NodeRegistry> {
    let mut r = NodeRegistry::new();
    r.register(PassthroughNode);
    r.register(ConstNode);
    r.register(FailNode);
    r.register(DelayNode);
    r.register(ApprovalNode);
    Arc::new(r)
}

// ─── Harness helpers ───────────────────────────────────────────────────────

fn node(id: &str, kind: &str, config: Value) -> NodeSpec {
    NodeSpec {
        id: id.into(),
        kind: kind.into(),
        config,
    }
}

fn edge(from: &str, to: &str) -> Edge {
    Edge {
        from: from.into(),
        to: to.into(),
        branch: None,
    }
}

fn branch_edge(from: &str, to: &str, branch: &str) -> Edge {
    Edge {
        from: from.into(),
        to: to.into(),
        branch: Some(branch.into()),
    }
}

fn wf(name: &str, nodes: Vec<NodeSpec>, edges: Vec<Edge>) -> Workflow {
    Workflow {
        id: Uuid::new_v4(),
        name: name.into(),
        nodes,
        edges,
    }
}

/// Runs the workflow with a fresh registry + approvals, collects all emitted
/// events, and returns `(status, merged_output, all_events, approvals)`.
async fn run_workflow(
    workflow: Workflow,
    input: Value,
) -> (RunStatus, Value, Vec<RunEvent>, Arc<ApprovalRegistry>) {
    run_workflow_with(workflow, input, CancellationToken::new()).await
}

async fn run_workflow_with(
    workflow: Workflow,
    input: Value,
    cancel: CancellationToken,
) -> (RunStatus, Value, Vec<RunEvent>, Arc<ApprovalRegistry>) {
    let registry = mock_registry();
    let approvals = Arc::new(ApprovalRegistry::new());
    let (tx, mut rx) = mpsc::unbounded_channel::<RunEvent>();
    let status = ff_executor::execute(
        &workflow,
        input,
        Uuid::new_v4(),
        registry,
        approvals.clone(),
        tx,
        cancel,
    )
    .await;

    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }
    let output = events
        .iter()
        .find_map(|ev| match ev {
            RunEvent::RunFinished { output, .. } => Some(output.clone()),
            _ => None,
        })
        .unwrap_or(Value::Null);
    (status, output, events, approvals)
}

fn failed_node_ids(events: &[RunEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            RunEvent::NodeFailed { node_id, .. } => Some(node_id.clone()),
            _ => None,
        })
        .collect()
}

fn skipped_nodes(events: &[RunEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            RunEvent::NodeSkipped {
                node_id, reason, ..
            } => Some((node_id.clone(), reason.clone())),
            _ => None,
        })
        .collect()
}

fn succeeded_node_ids(events: &[RunEvent]) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            RunEvent::NodeSucceeded { node_id, .. } => Some(node_id.clone()),
            _ => None,
        })
        .collect()
}

// ─── Tests ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn linear_chain_succeeds_and_emits_leaf_output() {
    let workflow = wf(
        "linear",
        vec![
            node("a", "mock.const", json!({ "value": 42 })),
            node("b", "mock.passthrough", json!({})),
        ],
        vec![edge("a", "b")],
    );
    let (status, output, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Succeeded);
    assert!(skipped_nodes(&events).is_empty());
    assert!(failed_node_ids(&events).is_empty());
    // b is the only leaf; its input is {inputs: {a: 42}}, passthrough returns that
    assert_eq!(output, json!({ "b": { "inputs": { "a": 42 } } }));
}

#[tokio::test]
async fn parallel_fanout_both_leaves_in_merged_output() {
    let workflow = wf(
        "fanout",
        vec![
            node("root", "mock.passthrough", json!({})),
            node("left", "mock.const", json!({ "value": "L" })),
            node("right", "mock.const", json!({ "value": "R" })),
        ],
        vec![edge("root", "left"), edge("root", "right")],
    );
    let (status, output, events, _) = run_workflow(workflow, json!({ "seed": 1 })).await;

    assert_eq!(status, RunStatus::Succeeded);
    assert_eq!(output, json!({ "left": "L", "right": "R" }));
    assert_eq!(succeeded_node_ids(&events).len(), 3);
}

#[tokio::test]
async fn single_fail_propagates_skip_to_downstream_only() {
    let workflow = wf(
        "failprop",
        vec![
            node("start", "mock.passthrough", json!({})),
            node("fails", "mock.fail", json!({ "error": "boom" })),
            node("downstream", "mock.passthrough", json!({})),
            node("parallel_ok", "mock.const", json!({ "value": "ok" })),
        ],
        vec![
            edge("start", "fails"),
            edge("start", "parallel_ok"),
            edge("fails", "downstream"),
        ],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Failed);

    // exactly one fail (the fail node itself)
    assert_eq!(failed_node_ids(&events), vec!["fails"]);

    // exactly one skip, with a reason naming the failed upstream
    let skipped = skipped_nodes(&events);
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "downstream");
    assert!(
        skipped[0].1.contains("fails"),
        "skip reason should name the blocker 'fails', got: {}",
        skipped[0].1
    );

    // parallel_ok ran independently
    assert!(succeeded_node_ids(&events).contains(&"parallel_ok".to_string()));
}

#[tokio::test]
async fn cancellation_during_run_yields_cancelled_status() {
    let workflow = wf(
        "cancellable",
        vec![node("slow", "mock.delay", json!({ "ms": 2000 }))],
        vec![],
    );
    let cancel = CancellationToken::new();
    let cancel_clone = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel_clone.cancel();
    });
    let (status, _, _, _) = run_workflow_with(workflow, Value::Null, cancel).await;
    assert_eq!(status, RunStatus::Cancelled);
}

#[tokio::test]
async fn approval_run_decision_completes_successfully() {
    let workflow = wf(
        "approval",
        vec![node("gate", "mock.approval", json!({}))],
        vec![],
    );

    // Replicate the test harness internals so we have access to the approvals
    // registry and the run_id BEFORE execute starts.
    let registry = mock_registry();
    let approvals = Arc::new(ApprovalRegistry::new());
    let (tx, mut rx) = mpsc::unbounded_channel::<RunEvent>();
    let cancel = CancellationToken::new();
    let run_id = Uuid::new_v4();

    let approvals_for_submit = approvals.clone();
    let submit_task = tokio::spawn(async move {
        // Retry briefly in case the AwaitingApproval hasn't registered yet.
        for _ in 0..50 {
            if approvals_for_submit
                .submit(run_id, "gate", ApprovalDecision::Run)
                .await
            {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    });

    let status = ff_executor::execute(
        &workflow,
        Value::Null,
        run_id,
        registry,
        approvals.clone(),
        tx,
        cancel,
    )
    .await;
    let mut events = Vec::new();
    while let Some(ev) = rx.recv().await {
        events.push(ev);
    }

    assert!(submit_task.await.unwrap(), "approval submit never landed");
    assert_eq!(status, RunStatus::Succeeded);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, RunEvent::AwaitingApproval { .. }))
            .count(),
        1
    );
    // gate output should reflect the Run decision
    let gate_output = events.iter().find_map(|e| match e {
        RunEvent::NodeSucceeded {
            node_id, output, ..
        } if node_id == "gate" => Some(output.clone()),
        _ => None,
    });
    assert_eq!(gate_output, Some(json!({ "decided": "run" })));
}

#[tokio::test]
async fn cycle_results_in_failed_run_with_all_skipped() {
    let workflow = wf(
        "cycle",
        vec![
            node("a", "mock.passthrough", json!({})),
            node("b", "mock.passthrough", json!({})),
        ],
        vec![edge("a", "b"), edge("b", "a")],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Failed);
    // No node ever succeeds in a cycle (no in_degree=0 root exists)
    assert!(succeeded_node_ids(&events).is_empty());
    // Both nodes are emitted as skipped
    let skipped: Vec<_> = skipped_nodes(&events).into_iter().map(|(n, _)| n).collect();
    assert!(skipped.contains(&"a".to_string()));
    assert!(skipped.contains(&"b".to_string()));
}

// ─── Conditional branching ─────────────────────────────────────────────────

#[tokio::test]
async fn branch_true_follows_true_leg_skips_false_leg() {
    let workflow = wf(
        "branch-true",
        vec![
            node("cond", "mock.const", json!({ "value": { "result": true } })),
            node("yes", "mock.const", json!({ "value": "yes-ran" })),
            node("no", "mock.const", json!({ "value": "no-ran" })),
        ],
        vec![
            branch_edge("cond", "yes", "true"),
            branch_edge("cond", "no", "false"),
        ],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Succeeded);
    let succeeded = succeeded_node_ids(&events);
    assert!(succeeded.contains(&"cond".to_string()));
    assert!(succeeded.contains(&"yes".to_string()));
    assert!(!succeeded.contains(&"no".to_string()));

    let skipped = skipped_nodes(&events);
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "no");
    assert!(
        skipped[0].1.contains("branch not taken"),
        "reason should name branching as cause: {}",
        skipped[0].1
    );
}

#[tokio::test]
async fn branch_false_follows_false_leg() {
    let workflow = wf(
        "branch-false",
        vec![
            node(
                "cond",
                "mock.const",
                json!({ "value": { "result": false } }),
            ),
            node("yes", "mock.const", json!({ "value": "yes-ran" })),
            node("no", "mock.const", json!({ "value": "no-ran" })),
        ],
        vec![
            branch_edge("cond", "yes", "true"),
            branch_edge("cond", "no", "false"),
        ],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Succeeded);
    let succeeded = succeeded_node_ids(&events);
    assert!(succeeded.contains(&"no".to_string()));
    assert!(!succeeded.contains(&"yes".to_string()));
}

#[tokio::test]
async fn unconditional_edge_runs_in_parallel_to_branch() {
    let workflow = wf(
        "branch-plus-uncond",
        vec![
            node("cond", "mock.const", json!({ "value": { "result": true } })),
            node("yes", "mock.const", json!({ "value": 1 })),
            node("no", "mock.const", json!({ "value": 0 })),
            node("sidecar", "mock.const", json!({ "value": "always" })),
        ],
        vec![
            branch_edge("cond", "yes", "true"),
            branch_edge("cond", "no", "false"),
            edge("cond", "sidecar"),
        ],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Succeeded);
    let succeeded = succeeded_node_ids(&events);
    assert!(succeeded.contains(&"yes".to_string()));
    assert!(succeeded.contains(&"sidecar".to_string()));
    assert!(!succeeded.contains(&"no".to_string()));
}

#[tokio::test]
async fn branch_gate_blocks_even_when_other_incoming_active() {
    // AND semantics: if any incoming edge is Skipped, the successor skips.
    // `merge` has one unconditional + one branch-false edge; because `cond`
    // produced `result:true`, the false-branch edge is Skipped, which gates
    // `merge` even though `other` would otherwise be ready.
    let workflow = wf(
        "branch-fan-in",
        vec![
            node("cond", "mock.const", json!({ "value": { "result": true } })),
            node("other", "mock.const", json!({ "value": "keep" })),
            node("merge", "mock.passthrough", json!({})),
        ],
        vec![
            branch_edge("cond", "merge", "false"),
            edge("other", "merge"),
        ],
    );
    let (status, _, events, _) = run_workflow(workflow, Value::Null).await;

    assert_eq!(status, RunStatus::Succeeded);
    assert!(!succeeded_node_ids(&events).contains(&"merge".to_string()));
    let skipped: Vec<_> = skipped_nodes(&events);
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "merge");
    assert!(
        skipped[0].1.contains("branch not taken"),
        "reason should name branching as cause: {}",
        skipped[0].1
    );
}

#[tokio::test]
async fn unconditional_edge_from_failing_node_skips_successor_with_upstream_reason() {
    let workflow = wf(
        "branch-fail-upstream",
        vec![
            node("boom", "mock.fail", json!({ "error": "nope" })),
            node("after", "mock.const", json!({ "value": 1 })),
        ],
        vec![edge("boom", "after")],
    );
    let (_, _, events, _) = run_workflow(workflow, Value::Null).await;
    let skipped: Vec<_> = skipped_nodes(&events);
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].0, "after");
    assert!(
        skipped[0].1.contains("blocked by upstream"),
        "expected upstream-failure reason, got: {}",
        skipped[0].1
    );
}
