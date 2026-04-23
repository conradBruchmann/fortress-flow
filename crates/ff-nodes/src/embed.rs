//! `llm.embed` — produces an embedding via Ollama `/api/embeddings`.
//!
//! The text comes either from `config.text` (optional, MiniJinja-inspired
//! literal) or is extracted from the upstream input (`content`, `text`, or a
//! direct string input).

use async_trait::async_trait;
use ff_core::{templating, Node, NodeError, RunCtx};
use ff_ollama::OllamaClient;
use serde::Deserialize;
use serde_json::{json, Value};

pub struct LlmEmbedNode {
    pub client: OllamaClient,
}

#[derive(Deserialize)]
struct EmbedCfg {
    #[serde(default = "default_model")]
    model: String,
    /// If set, this text is embedded. Otherwise extracted from upstream.
    #[serde(default)]
    text: Option<String>,
    /// Prefix prepended to the text. For `nomic-embed-text` that should be
    /// `search_document: ` on ingest and `search_query: ` on retrieval
    /// (asymmetric retrieval). Without a prefix the ranking is noticeably
    /// worse.
    #[serde(default)]
    prefix: Option<String>,
}

fn default_model() -> String {
    "nomic-embed-text".into()
}

#[async_trait]
impl Node for LlmEmbedNode {
    fn kind(&self) -> &'static str {
        "llm.embed"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "LLM Embed",
            "description": "Produces an embedding vector (float array) via Ollama. Default model `nomic-embed-text` (must be installed). If `text` is empty, the upstream input is extracted: string directly, otherwise `content` or `text` field, otherwise the whole input stringified. Output: {embedding, model, dim, source_text}.",
            "properties": {
                "model": {
                    "type": "string",
                    "default": "nomic-embed-text",
                    "description": "Ollama embedding model. Typical: `nomic-embed-text`, `mxbai-embed-large`, `snowflake-arctic-embed`."
                },
                "text": {
                    "type": "string",
                    "description": "Optional: fixed text. Otherwise taken from upstream input. Supports MiniJinja — reference upstream data with {{ inputs.<pred_id>.<field> }}.",
                    "x-ff-widget": "jinja"
                },
                "prefix": {
                    "type": "string",
                    "description": "Prefix for asymmetric retrieval. For `nomic-embed-text`: `search_document: ` on ingest, `search_query: ` on retrieval. Without a prefix, semantic queries produce less well-differentiated results."
                }
            },
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let rendered = templating::render_value(config, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("config template: {e}")))?;
        let cfg: EmbedCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let base = cfg.text.clone().unwrap_or_else(|| extract_text(&input));
        if base.trim().is_empty() {
            return Err(NodeError::InvalidConfig(
                "no text to embed (config.text empty and no usable upstream)".into(),
            ));
        }
        let text = match &cfg.prefix {
            Some(p) => format!("{p}{base}"),
            None => base.clone(),
        };

        let fut = self.client.embed(&cfg.model, &text);
        let embedding = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(NodeError::Cancelled),
            r = fut => r.map_err(|e| NodeError::ExecutionFailed(e.to_string()))?,
        };

        let dim = embedding.len();
        // source_text = original text without the prefix — the prefix is a
        // retrieval detail, not part of the stored original content.
        Ok(json!({
            "embedding": embedding,
            "model": cfg.model,
            "dim": dim,
            "source_text": base,
        }))
    }
}

/// Finds the text to embed: direct string, common text fields, or
/// recursively under `inputs.*` (the executor wraps upstream as `{inputs: {...}}`).
fn extract_text(input: &Value) -> String {
    if let Some(t) = find_text(input) {
        return t;
    }
    input.to_string()
}

fn find_text(v: &Value) -> Option<String> {
    if let Value::String(s) = v {
        return Some(s.clone());
    }
    if let Some(map) = v.as_object() {
        for key in ["content", "text", "source_text", "body_text", "stdout"] {
            if let Some(Value::String(s)) = map.get(key) {
                return Some(s.clone());
            }
        }
        if let Some(Value::Object(inputs)) = map.get("inputs") {
            for val in inputs.values() {
                if let Some(found) = find_text(val) {
                    return Some(found);
                }
            }
        }
    }
    None
}
