use async_trait::async_trait;
use ff_core::{now_rfc3339, Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};

/// `trigger.cron` — metadata trigger. On fire the node returns
/// `{fired_at, expression}` so downstream nodes know this is a scheduled run.
/// The scheduler lives in the server and starts the run; the node itself has
/// no logic beyond passthrough.
pub struct CronTriggerNode;

#[derive(Deserialize)]
struct CronCfg {
    expression: String,
    #[serde(default)]
    #[allow(dead_code)]
    timezone: Option<String>,
}

#[async_trait]
impl Node for CronTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.cron"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Cron Trigger",
            "description": "Time-triggered. 5-field expression ('min hour day month dow', e.g. '0 8 * * *' for every day at 08:00) or 6-field ('sec min hour day month dow', e.g. '0 */5 * * * *' every 5 minutes). 5-field expressions are expanded internally to 6-field (seconds=0).",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "Cron expression"
                },
                "timezone": {
                    "type": "string",
                    "default": "UTC",
                    "description": "Only UTC is supported for now"
                }
            },
            "required": ["expression"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        _input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: CronCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        Ok(json!({
            "fired_at": now_rfc3339(),
            "expression": cfg.expression,
        }))
    }
}
