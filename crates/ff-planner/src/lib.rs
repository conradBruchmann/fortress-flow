// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! ff-planner — LLM-driven workflow planner with a critic/retry loop.
//!
//! Flow: system prompt built from node schemas → Ollama JSON mode → parse and
//! validate against per-node configs + edge integrity + cycle check. On
//! errors, retry up to 2× with the validation errors as feedback.

use ff_core::{NodeRegistry, Workflow};
use ff_ollama::{ChatMessage, ChatRequest, LlmClient};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use thiserror::Error;

const DEFAULT_MAX_ATTEMPTS: usize = 3;

/// Number of plan/validate/retry attempts. Resolution order:
/// `$FF_PLANNER_MAX_ATTEMPTS` if set and parseable, else 3.
/// Clamped to 1..=10 so a stray env var can't cause runaway retries.
fn max_attempts() -> usize {
    std::env::var("FF_PLANNER_MAX_ATTEMPTS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(DEFAULT_MAX_ATTEMPTS)
        .clamp(1, 10)
}

#[derive(Debug, Clone, Deserialize)]
pub struct PlanRequest {
    pub model: String,
    pub user_prompt: String,
    #[serde(default)]
    pub current_workflow: Option<Workflow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanResponse {
    pub workflow: Workflow,
    pub explanation: String,
    pub attempts: usize,
    pub model: String,
}

#[derive(Debug, Error)]
pub enum PlannerError {
    #[error("ollama error: {0}")]
    Ollama(#[from] ff_ollama::OllamaError),
    #[error("planner gave up after {attempts} attempts:\n{last_error}")]
    GaveUp { attempts: usize, last_error: String },
}

/// Turns a natural-language prompt into a validated [`Workflow`].
///
/// Builds a system prompt from the registry's node schemas, calls the
/// `LlmClient` in JSON mode, and validates the response against each node's
/// schema plus edge integrity plus cycle detection. If validation fails,
/// the errors are fed back to the model as a follow-up user message and
/// the call is retried, up to [`max_attempts`] times total (3 by default,
/// overridable via `$FF_PLANNER_MAX_ATTEMPTS`).
///
/// Uses `&dyn LlmClient` rather than a concrete type so tests can swap in a
/// mock without touching Ollama — see `tests/regression.rs`.
///
/// # Example
///
/// ```no_run
/// # use std::sync::Arc;
/// # use ff_planner::{plan, PlanRequest};
/// # async fn demo(
/// #     client: &dyn ff_ollama::LlmClient,
/// #     registry: Arc<ff_core::NodeRegistry>,
/// # ) -> Result<(), ff_planner::PlannerError> {
/// let response = plan(client, registry, PlanRequest {
///     model: "qwen3-coder:30b".into(),
///     user_prompt: "Log 'hello' once, then stop.".into(),
///     current_workflow: None,
/// }).await?;
/// assert!(!response.workflow.nodes.is_empty());
/// println!("generated in {} attempt(s): {}", response.attempts, response.explanation);
/// # Ok(())
/// # }
/// ```
pub async fn plan(
    client: &dyn LlmClient,
    registry: Arc<NodeRegistry>,
    req: PlanRequest,
) -> Result<PlanResponse, PlannerError> {
    let system = build_system_prompt(&registry, req.current_workflow.as_ref());
    let mut messages = vec![
        ChatMessage {
            role: "system".into(),
            content: system,
        },
        ChatMessage {
            role: "user".into(),
            content: req.user_prompt.clone(),
        },
    ];

    let attempts_cap = max_attempts();
    let mut last_error = String::new();
    for attempt in 0..attempts_cap {
        let chat_req = ChatRequest {
            model: req.model.clone(),
            messages: messages.clone(),
            options: None,
        };
        tracing::info!(model = %req.model, attempt, "calling ollama for plan");
        let resp = client.chat_json(&chat_req).await?;

        match parse_and_validate(&resp, &registry) {
            Ok((workflow, explanation)) => {
                return Ok(PlanResponse {
                    workflow,
                    explanation,
                    attempts: attempt + 1,
                    model: req.model,
                });
            }
            Err(e) => {
                last_error = e.clone();
                tracing::warn!(attempt, error = %e, "planner output invalid; retrying");
                messages.push(ChatMessage {
                    role: "assistant".into(),
                    content: resp,
                });
                messages.push(ChatMessage {
                    role: "user".into(),
                    content: format!(
                        "The last response was invalid. Problems:\n\n{e}\n\n\
                         Please return the CORRECTED JSON object \
                         (JSON ONLY — no extra prose, no markdown wrappers)."
                    ),
                });
            }
        }
    }
    Err(PlannerError::GaveUp {
        attempts: attempts_cap,
        last_error,
    })
}

fn build_system_prompt(registry: &NodeRegistry, current: Option<&Workflow>) -> String {
    let mut s = String::new();
    s.push_str("You are the workflow planner for Fortress Flow. ");
    s.push_str("From a natural-language description you build a DAG out of the node types listed below.\n\n");

    s.push_str("RESPONSE FORMAT (always exactly this structure, JSON only):\n");
    s.push_str(
        "{\n  \"explanation\": \"<one sentence describing what the workflow does>\",\n  \"workflow\": {\n    \"name\": \"<short name>\",\n    \"nodes\": [ {\"id\": \"<unique>\", \"kind\": \"<type from the list>\", \"config\": { ... }} ],\n    \"edges\": [ {\"from\": \"<node-id>\", \"to\": \"<node-id>\"} ]\n  }\n}\n\n",
    );

    s.push_str("AVAILABLE NODE TYPES (config must match the JSON schema exactly):\n\n");
    let mut kinds: Vec<&str> = registry.kinds().collect();
    kinds.sort();
    for kind in kinds {
        if let Some(node) = registry.get(kind) {
            let schema = node.schema();
            let pretty = serde_json::to_string_pretty(&schema).unwrap_or_default();
            s.push_str(&format!("=== {kind} ===\n{pretty}\n\n"));
        }
    }

    s.push_str("RULES:\n");
    s.push_str("- Every workflow MUST start with exactly one trigger.* node (in_degree=0).\n");
    s.push_str("- Node IDs must be unique, short, descriptive (snake_case).\n");
    s.push_str("- Edges must reference existing node IDs.\n");
    s.push_str("- NO cycles.\n");
    s.push_str("- Only use node kinds from the list above.\n");
    s.push_str(
        "- Respond with the JSON object ONLY — no markdown code block, no surrounding prose.\n\n",
    );

    s.push_str("TEMPLATING (CRITICAL — read before writing `config` values):\n");
    s.push_str(
        "Fields marked `x-ff-widget: \"jinja\"` in the schema accept MiniJinja templates.\n",
    );
    s.push_str("Inside those fields, reference upstream data with:\n");
    s.push_str("    {{ inputs.<predecessor-node-id>.<field> }}\n\n");
    s.push_str("NEVER use `{{ outputs.xxx }}`, `{{ vars.xxx }}`, `{{ <node_id>.field }}`.\n");
    s.push_str("The ONLY valid top-level variable is `inputs`. Everything else is undefined and fails the run.\n\n");
    s.push_str("Output-field cheat-sheet (what `inputs.<pred>.<field>` resolves to):\n");
    s.push_str("  • http.request  → {status, headers, body_text, body_json}  (body_json only if Content-Type is JSON)\n");
    s.push_str("  • llm.call      → {content, model}    — .content holds the generated text\n");
    s.push_str("  • llm.stream    → {content, model}\n");
    s.push_str(
        "  • transform     → whatever the jq expression returns (usually the transformed value)\n",
    );
    s.push_str("  • template      → a string (the rendered result)\n");
    s.push_str("  • trigger.cron  → {fired_at}\n");
    s.push_str("  • trigger.webhook → {method, headers, body, fired_at}\n");
    s.push_str("  • trigger.filewatch → {event, path, filename, fired_at}\n");
    s.push_str("  • trigger.mail  → {uid, subject, from, to, date, body_text, body_html, headers, fired_at}\n");
    s.push_str("  • imap.fetch    → {count, messages:[{uid, subject, from, body_text, ...}]}\n");
    s.push_str("  • if            → {result: bool, expression}\n");
    s.push_str("  • vector.query  → {matches:[{score, id, source_text, ...}]}\n\n");

    s.push_str("EXAMPLE 1 — User: \"Ping the health endpoint and log the result.\"\n");
    s.push_str(r#"{"explanation":"Pings the local health endpoint and logs the result.","workflow":{"name":"health-ping","nodes":[{"id":"start","kind":"trigger.manual","config":{}},{"id":"ping","kind":"http.request","config":{"method":"GET","url":"http://127.0.0.1:27489/api/health"}},{"id":"log_result","kind":"log","config":{"level":"info","message":"HTTP {{ inputs.ping.status }} — ping done"}}],"edges":[{"from":"start","to":"ping"},{"from":"ping","to":"log_result"}]}}"#);
    s.push('\n');
    s.push_str("EXAMPLE 2 (fetch + LLM summary + log with templating) — User: \"Fetch a web page, let the LLM summarize it, log the summary.\"\n");
    s.push_str(r#"{"explanation":"Fetches a URL, summarizes the body via the LLM, logs the summary.","workflow":{"name":"page-summary","nodes":[{"id":"start","kind":"trigger.manual","config":{}},{"id":"fetch","kind":"http.request","config":{"method":"GET","url":"https://example.com"}},{"id":"summarize","kind":"llm.call","config":{"model":"qwen3-coder:30b","system":"You summarize web pages in 2 sentences.","prompt":"Page body:\n\n{{ inputs.fetch.body_text }}","include_input":false}},{"id":"log_summary","kind":"log","config":{"level":"info","message":"Summary: {{ inputs.summarize.content }}"}}],"edges":[{"from":"start","to":"fetch"},{"from":"fetch","to":"summarize"},{"from":"summarize","to":"log_summary"}]}}"#);
    s.push('\n');

    if let Some(wf) = current {
        s.push_str("\nCURRENT WORKFLOW (please modify according to the new instruction; return the FULL new workflow, not just a diff):\n");
        s.push_str(&serde_json::to_string_pretty(wf).unwrap_or_default());
        s.push('\n');
    }

    s
}

fn parse_and_validate(resp: &str, registry: &NodeRegistry) -> Result<(Workflow, String), String> {
    let outer: Value = serde_json::from_str(resp)
        .map_err(|e| format!("response was not valid JSON: {e}\n\nraw:\n{resp}"))?;

    let explanation = outer
        .get("explanation")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let wf_value = outer
        .get("workflow")
        .ok_or_else(|| "missing top-level 'workflow' field.".to_string())?;

    let workflow: Workflow = serde_json::from_value(wf_value.clone())
        .map_err(|e| format!("'workflow' has wrong structure: {e}"))?;

    let mut errors = Vec::new();

    let mut seen_ids = HashSet::new();
    for node in &workflow.nodes {
        if !seen_ids.insert(node.id.clone()) {
            errors.push(format!("duplicate node id: {}", node.id));
        }
    }

    for node in &workflow.nodes {
        match registry.get(&node.kind) {
            None => errors.push(format!(
                "unknown node kind: '{}' (node-id: {})",
                node.kind, node.id
            )),
            Some(n) => {
                let schema = n.schema();
                match jsonschema::validator_for(&schema) {
                    Ok(validator) => {
                        for ve in validator.iter_errors(&node.config) {
                            errors.push(format!("node '{}' (kind {}): {}", node.id, node.kind, ve));
                        }
                    }
                    Err(e) => {
                        errors.push(format!(
                            "internal: cannot compile schema for {}: {e}",
                            node.kind
                        ));
                    }
                }
            }
        }
    }

    let id_set: HashSet<_> = workflow.nodes.iter().map(|n| n.id.clone()).collect();
    for edge in &workflow.edges {
        if !id_set.contains(&edge.from) {
            errors.push(format!("edge.from references unknown node: {}", edge.from));
        }
        if !id_set.contains(&edge.to) {
            errors.push(format!("edge.to references unknown node: {}", edge.to));
        }
    }

    if has_cycle(&workflow) {
        errors.push("graph contains a cycle.".to_string());
    }

    let trigger_count = workflow
        .nodes
        .iter()
        .filter(|n| n.kind.starts_with("trigger."))
        .count();
    if trigger_count == 0 {
        errors.push("missing a trigger node (kind must start with 'trigger.').".to_string());
    }

    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    Ok((workflow, explanation))
}

fn has_cycle(wf: &Workflow) -> bool {
    let mut in_degree: HashMap<String, usize> =
        wf.nodes.iter().map(|n| (n.id.clone(), 0)).collect();
    for e in &wf.edges {
        if let Some(d) = in_degree.get_mut(&e.to) {
            *d += 1;
        }
    }
    let mut succs: HashMap<String, Vec<String>> = HashMap::new();
    for e in &wf.edges {
        succs.entry(e.from.clone()).or_default().push(e.to.clone());
    }
    let mut ready: Vec<String> = in_degree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    let mut processed = 0usize;
    while let Some(id) = ready.pop() {
        processed += 1;
        if let Some(s) = succs.get(&id).cloned() {
            for next in s {
                if let Some(d) = in_degree.get_mut(&next) {
                    *d = d.saturating_sub(1);
                    if *d == 0 {
                        ready.push(next);
                    }
                }
            }
        }
    }
    processed != wf.nodes.len()
}
