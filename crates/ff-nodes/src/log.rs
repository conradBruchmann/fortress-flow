use async_trait::async_trait;
use ff_core::{templating, Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};

/// `log` — emits a log line and passes the input through. The message is a
/// MiniJinja template evaluated against the upstream data.
pub struct LogNode;

#[derive(Deserialize)]
struct LogCfg {
    #[serde(default = "default_level")]
    level: String,
    message: String,
}

fn default_level() -> String {
    "info".to_string()
}

#[async_trait]
impl Node for LogNode {
    fn kind(&self) -> &'static str {
        "log"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Log",
            "description": "Emits a log line and passes its input through unchanged. The `message` field supports MiniJinja over upstream data.",
            "properties": {
                "level":   { "type": "string", "enum": ["debug","info","warn","error"], "default": "info" },
                "message": {
                    "type": "string",
                    "description": "MiniJinja template. Example: 'Got {{ status }} from {{ inputs.fetch.url }}'.",
                    "x-ff-widget": "jinja"
                }
            },
            "required": ["message"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: LogCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        let message = templating::render_string(&cfg.message, &input)
            .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;
        ctx.log(&cfg.level, message);
        Ok(input)
    }
}
