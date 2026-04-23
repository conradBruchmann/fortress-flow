//! Regression tests for the planner's critic-retry loop.
//!
//! Uses a `MockLlm` that replays canned responses in order. Every test
//! asserts the full visible behavior: whether plan succeeded, how many
//! attempts it took, and what the resulting DAG looks like. This is the
//! harness that catches system-prompt regressions before users do.

use async_trait::async_trait;
use ff_core::{Node, NodeError, NodeRegistry, RunCtx};
use ff_ollama::{ChatRequest, LlmClient, OllamaError};
use ff_planner::{plan, PlanRequest, PlannerError};
use serde_json::{json, Value};
use std::{collections::VecDeque, sync::Arc};
use tokio::sync::Mutex;

// ─── Mock LLM ──────────────────────────────────────────────────────────────

struct MockLlm {
    canned: Mutex<VecDeque<String>>,
    calls: Mutex<usize>,
    last_system: Mutex<Option<String>>,
}

impl MockLlm {
    fn new(responses: &[&str]) -> Self {
        Self {
            canned: Mutex::new(responses.iter().map(|s| s.to_string()).collect()),
            calls: Mutex::new(0),
            last_system: Mutex::new(None),
        }
    }

    async fn call_count(&self) -> usize {
        *self.calls.lock().await
    }

    async fn last_system_prompt(&self) -> Option<String> {
        self.last_system.lock().await.clone()
    }
}

#[async_trait]
impl LlmClient for MockLlm {
    async fn chat_json(&self, req: &ChatRequest) -> Result<String, OllamaError> {
        *self.calls.lock().await += 1;
        if let Some(system) = req
            .messages
            .iter()
            .find(|m| m.role == "system")
            .map(|m| m.content.clone())
        {
            *self.last_system.lock().await = Some(system);
        }
        self.canned
            .lock()
            .await
            .pop_front()
            .ok_or(OllamaError::UnexpectedResponse)
    }
}

// ─── Test registry ─────────────────────────────────────────────────────────

/// Minimal registry covering the kinds we reference in the test workflows.
/// Schemas are tight enough that invalid configs get rejected by the
/// planner's per-node validator.
struct TestTriggerNode;
#[async_trait]
impl Node for TestTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.test"
    }
    fn schema(&self) -> Value {
        json!({ "type": "object", "additionalProperties": false })
    }
    async fn execute(&self, _cfg: &Value, input: Value, _ctx: &RunCtx) -> Result<Value, NodeError> {
        Ok(input)
    }
}

struct TestLogNode;
#[async_trait]
impl Node for TestLogNode {
    fn kind(&self) -> &'static str {
        "log"
    }
    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "message": { "type": "string" },
                "level":   { "type": "string", "enum": ["debug", "info", "warn", "error"] }
            },
            "required": ["message"],
            "additionalProperties": false
        })
    }
    async fn execute(&self, _cfg: &Value, input: Value, _ctx: &RunCtx) -> Result<Value, NodeError> {
        Ok(input)
    }
}

fn test_registry() -> Arc<NodeRegistry> {
    let mut r = NodeRegistry::new();
    r.register(TestTriggerNode);
    r.register(TestLogNode);
    Arc::new(r)
}

fn req(user_prompt: &str) -> PlanRequest {
    PlanRequest {
        model: "mock".into(),
        user_prompt: user_prompt.into(),
        current_workflow: None,
    }
}

// ─── Canned JSON responses ─────────────────────────────────────────────────

const VALID_DAG: &str = r#"{
  "explanation": "logs hello",
  "workflow": {
    "name": "hello",
    "nodes": [
      { "id": "start", "kind": "trigger.test", "config": {} },
      { "id": "say",   "kind": "log",          "config": { "message": "hi", "level": "info" } }
    ],
    "edges": [ { "from": "start", "to": "say" } ]
  }
}"#;

const MALFORMED_JSON: &str = "not json at all {";

const UNKNOWN_KIND_DAG: &str = r#"{
  "explanation": "tries an unknown kind",
  "workflow": {
    "name": "bad",
    "nodes": [
      { "id": "start", "kind": "trigger.test", "config": {} },
      { "id": "x",     "kind": "does.not.exist", "config": {} }
    ],
    "edges": [ { "from": "start", "to": "x" } ]
  }
}"#;

const MISSING_TRIGGER_DAG: &str = r#"{
  "explanation": "no trigger",
  "workflow": {
    "name": "notrigger",
    "nodes": [
      { "id": "say", "kind": "log", "config": { "message": "orphan" } }
    ],
    "edges": []
  }
}"#;

const CYCLE_DAG: &str = r#"{
  "explanation": "has a cycle",
  "workflow": {
    "name": "cycle",
    "nodes": [
      { "id": "start", "kind": "trigger.test", "config": {} },
      { "id": "a",     "kind": "log",          "config": { "message": "a" } },
      { "id": "b",     "kind": "log",          "config": { "message": "b" } }
    ],
    "edges": [
      { "from": "start", "to": "a" },
      { "from": "a", "to": "b" },
      { "from": "b", "to": "a" }
    ]
  }
}"#;

const BAD_CONFIG_DAG: &str = r#"{
  "explanation": "log without required message",
  "workflow": {
    "name": "badcfg",
    "nodes": [
      { "id": "start", "kind": "trigger.test", "config": {} },
      { "id": "say",   "kind": "log",          "config": {} }
    ],
    "edges": [ { "from": "start", "to": "say" } ]
  }
}"#;

// ─── Tests ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn valid_dag_on_first_attempt_succeeds() {
    let llm = MockLlm::new(&[VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 1);
    assert_eq!(resp.workflow.name, "hello");
    assert_eq!(resp.workflow.nodes.len(), 2);
    assert_eq!(llm.call_count().await, 1);
}

#[tokio::test]
async fn malformed_json_triggers_retry_then_succeeds() {
    let llm = MockLlm::new(&[MALFORMED_JSON, VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 2, "should have retried once");
    assert_eq!(resp.workflow.name, "hello");
    assert_eq!(llm.call_count().await, 2);
}

#[tokio::test]
async fn unknown_kind_triggers_retry_then_succeeds() {
    let llm = MockLlm::new(&[UNKNOWN_KIND_DAG, VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 2);
    assert_eq!(resp.workflow.name, "hello");
}

#[tokio::test]
async fn missing_trigger_triggers_retry_then_succeeds() {
    let llm = MockLlm::new(&[MISSING_TRIGGER_DAG, VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 2);
}

#[tokio::test]
async fn cycle_triggers_retry_then_succeeds() {
    let llm = MockLlm::new(&[CYCLE_DAG, VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 2);
    assert_eq!(resp.workflow.nodes.len(), 2);
}

#[tokio::test]
async fn schema_violation_in_config_triggers_retry() {
    // The log node requires `message`; returning log without it is invalid.
    let llm = MockLlm::new(&[BAD_CONFIG_DAG, VALID_DAG]);
    let resp = plan(&llm, test_registry(), req("log hello")).await.unwrap();
    assert_eq!(resp.attempts, 2);
}

#[tokio::test]
async fn gives_up_after_three_invalid_attempts() {
    // 3 bad responses → no valid DAG → GaveUp
    let llm = MockLlm::new(&[MALFORMED_JSON, UNKNOWN_KIND_DAG, CYCLE_DAG]);
    let err = plan(&llm, test_registry(), req("log hello"))
        .await
        .unwrap_err();
    match err {
        PlannerError::GaveUp {
            attempts,
            last_error,
        } => {
            assert_eq!(attempts, 3);
            // last error should mention something about the third attempt
            // (cycle in this case)
            assert!(
                last_error.to_lowercase().contains("zyklus")
                    || last_error.to_lowercase().contains("cycle"),
                "expected last_error to mention the cycle, got: {last_error}"
            );
        }
        other => panic!("expected GaveUp, got {other:?}"),
    }
    assert_eq!(llm.call_count().await, 3);
}

/// Regression for the "LLM invents `{{ outputs.foo }}`" class of bugs.
/// The planner's system prompt must explicitly name `inputs.<pred-id>.*`
/// as the ONLY valid variable scope, forbid `outputs.xxx`, and include a
/// worked example that shows the pattern — otherwise models fall back to
/// their training-set defaults and produce invalid templates that only
/// blow up at run time with "undefined value".
///
/// This test doesn't re-run the LLM; it asserts the system prompt that
/// goes *into* the LLM contains the anti-footgun language. Cheap,
/// stable, and catches regressions when someone rewrites the prompt.
#[tokio::test]
async fn system_prompt_explains_inputs_templating_and_forbids_outputs() {
    let llm = Arc::new(MockLlm::new(&[VALID_DAG]));
    plan(&*llm, test_registry(), req("log hello"))
        .await
        .unwrap();

    let prompt = llm
        .last_system_prompt()
        .await
        .expect("mock should have captured a system prompt");

    // The scope of the only valid variable MUST be spelled out.
    assert!(
        prompt.contains("inputs.<predecessor-node-id>"),
        "system prompt is missing the inputs.<pred>.<field> documentation"
    );

    // Warn loudly against the class of hallucination we saw in the wild.
    assert!(
        prompt.contains("outputs.xxx") || prompt.contains("NEVER use"),
        "system prompt is missing the 'do not use outputs.xxx' warning"
    );

    // At least one worked templating example with inputs.<...>.content or
    // similar, otherwise few-shot learning can't lock the pattern in.
    assert!(
        prompt.contains("{{ inputs."),
        "system prompt needs an example that shows `{{{{ inputs.<pred>.<field> }}}}`"
    );
}
