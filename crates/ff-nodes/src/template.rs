//! `template` — MiniJinja template rendered over upstream data.
//!
//! Output is a string. Typically fed directly into HTTP bodies, shell
//! commands, or LLM prompts. Upstream data is the root context —
//! `{{ field }}` addresses the input object directly,
//! `{{ inputs.node_id.field }}` reaches into multiple predecessors.

use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use minijinja::Environment;
use serde::Deserialize;
use serde_json::{json, Value};

pub struct TemplateNode;

#[derive(Deserialize)]
struct TemplateCfg {
    template: String,
}

#[async_trait]
impl Node for TemplateNode {
    fn kind(&self) -> &'static str {
        "template"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Template (MiniJinja)",
            "description": "Renders a MiniJinja template (Jinja2-compatible) against the upstream JSON. Output is the rendered string. Example: 'Hello {{ name }}, you have {{ count }} messages.' or '{{ inputs.fetch.body_json.user.email }}'.",
            "properties": {
                "template": {
                    "type": "string",
                    "description": "Jinja2 template. The upstream object is available as the root context."
                }
            },
            "required": ["template"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: TemplateCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        let env = Environment::new();
        let rendered = env
            .render_str(&cfg.template, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("template render: {e}")))?;
        Ok(Value::String(rendered))
    }
}
