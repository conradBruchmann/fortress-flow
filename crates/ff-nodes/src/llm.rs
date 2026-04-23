use async_trait::async_trait;
use ff_core::{templating, Node, NodeError, RunCtx};
use ff_ollama::{ChatMessage, ChatRequest, OllamaClient};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};

/// Renders `prompt`/`system` (and any other string leaf) in a config against
/// the upstream input. Shared between `llm.call` and `llm.stream`.
fn render_config(config: &Value, input: &Value) -> Result<Value, NodeError> {
    templating::render_value(config, input)
        .map_err(|e| NodeError::ExecutionFailed(format!("config template: {e}")))
}

/// Shared config for `llm.call` and `llm.stream`.
#[derive(Deserialize)]
struct LlmCfg {
    model: String,
    prompt: String,
    #[serde(default)]
    system: Option<String>,
    #[serde(default = "default_true")]
    include_input: bool,
    #[serde(default)]
    options: Option<Value>,
    #[serde(default)]
    format: Option<String>,
}

fn default_true() -> bool {
    true
}

fn build_messages(cfg: &LlmCfg, input: &Value) -> Vec<ChatMessage> {
    let mut messages = Vec::new();
    if let Some(sys) = &cfg.system {
        messages.push(ChatMessage {
            role: "system".into(),
            content: sys.clone(),
        });
    }
    let content = if cfg.include_input && !input.is_null() && !is_empty_object(input) {
        format!(
            "{}\n\n--- UPSTREAM INPUT ---\n{}",
            cfg.prompt,
            serde_json::to_string_pretty(input).unwrap_or_else(|_| input.to_string())
        )
    } else {
        cfg.prompt.clone()
    };
    messages.push(ChatMessage {
        role: "user".into(),
        content,
    });
    messages
}

fn is_empty_object(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.is_empty())
}

fn base_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "model":         { "type": "string", "description": "Ollama model name, e.g. qwen3-coder:30b" },
            "prompt":        {
                "type": "string",
                "description": "Prompt to the model. Supports MiniJinja — reference upstream data with {{ inputs.<pred_id>.<field> }}.",
                "x-ff-widget": "jinja"
            },
            "system":        {
                "type": "string",
                "description": "Optional system prompt. Supports MiniJinja.",
                "x-ff-widget": "jinja"
            },
            "include_input": { "type": "boolean", "default": true,
                               "description": "Appends the upstream JSON as context to the prompt" },
            "options":       { "type": "object", "description": "Ollama options such as temperature, top_p, num_predict" },
            "format":        { "type": "string", "enum": ["json"],
                               "description": "Enables Ollama JSON mode (response is guaranteed JSON)" }
        },
        "required": ["model", "prompt"],
        "additionalProperties": false
    })
}

async fn call_nonstreaming(
    client: &OllamaClient,
    cfg: &LlmCfg,
    input: Value,
    ctx: &RunCtx,
) -> Result<Value, NodeError> {
    let req = ChatRequest {
        model: cfg.model.clone(),
        messages: build_messages(cfg, &input),
        options: cfg.options.clone(),
    };

    let fut = async {
        if cfg.format.as_deref() == Some("json") {
            client.chat_json(&req).await
        } else {
            client.chat_text(&req).await
        }
    };

    let content = tokio::select! {
        _ = ctx.cancel.cancelled() => return Err(NodeError::Cancelled),
        r = fut => r.map_err(|e| NodeError::ExecutionFailed(e.to_string()))?,
    };

    Ok(json!({
        "content": content,
        "model": cfg.model,
    }))
}

// ─── llm.call ──────────────────────────────────────────────────────────────

pub struct LlmCallNode {
    pub client: OllamaClient,
}

#[async_trait]
impl Node for LlmCallNode {
    fn kind(&self) -> &'static str {
        "llm.call"
    }

    fn schema(&self) -> Value {
        let mut s = base_schema();
        s["title"] = json!("LLM Call");
        s["description"] =
            json!("Single-shot Ollama call. Response as text (or JSON when format=json).");
        s
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let rendered = render_config(config, &input)?;
        let cfg: LlmCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        call_nonstreaming(&self.client, &cfg, input, ctx).await
    }
}

// ─── llm.stream ────────────────────────────────────────────────────────────

pub struct LlmStreamNode {
    pub client: OllamaClient,
}

#[async_trait]
impl Node for LlmStreamNode {
    fn kind(&self) -> &'static str {
        "llm.stream"
    }

    fn schema(&self) -> Value {
        let mut s = base_schema();
        s["title"] = json!("LLM Stream");
        s["description"] = json!("Ollama call with token stream. Emits node_progress events; the final output is the full text.");
        // format=json makes little sense for streaming — Ollama would still
        // stream individual fragments, but the dedup UI expects text. So the
        // stream variant doesn't expose a format key.
        if let Value::Object(props) = &mut s["properties"] {
            props.remove("format");
        }
        s
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let rendered = render_config(config, &input)?;
        let cfg: LlmCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let req = ChatRequest {
            model: cfg.model.clone(),
            messages: build_messages(&cfg, &input),
            options: cfg.options.clone(),
        };

        let mut stream = self
            .client
            .chat_stream(&req)
            .await
            .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;

        let mut accum = String::new();
        loop {
            tokio::select! {
                _ = ctx.cancel.cancelled() => return Err(NodeError::Cancelled),
                next = stream.next() => match next {
                    None => break,
                    Some(Err(e)) => return Err(NodeError::ExecutionFailed(e.to_string())),
                    Some(Ok(chunk)) => {
                        if let Some(msg) = chunk.message {
                            if !msg.content.is_empty() {
                                accum.push_str(&msg.content);
                                ctx.progress(&msg.content);
                            }
                        }
                        if chunk.done { break; }
                    }
                }
            }
        }

        Ok(json!({
            "content": accum,
            "model": cfg.model,
        }))
    }
}
