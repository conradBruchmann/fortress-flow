use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use serde_json::{json, Value};

/// `trigger.manual` — passes the workflow input through unchanged.
pub struct ManualTriggerNode;

#[async_trait]
impl Node for ManualTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.manual"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Manual Trigger",
            "description": "Entry point. Passes the run input through unchanged.",
            "properties": {},
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        _config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        Ok(input)
    }
}
