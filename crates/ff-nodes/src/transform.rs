//! `transform` — jq expression over upstream JSON via `jaq` (pure Rust, no
//! shell-out). Multiple outputs are collapsed into an array; a single output
//! is returned directly.

use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use jaq_interpret::{Ctx, FilterT, ParseCtx, RcIter, Val};
use serde::Deserialize;
use serde_json::{json, Value};

pub struct TransformNode;

#[derive(Deserialize)]
struct TransformCfg {
    expression: String,
}

#[async_trait]
impl Node for TransformNode {
    fn kind(&self) -> &'static str {
        "transform"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Transform (jq)",
            "description": "Applies a jq expression to the upstream JSON (jaq backend, no shell-out). Multiple results return an array; a single result returns the value directly. Example: `.inputs.fetch.body_json | map(.name)`.",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "jq expression. Input is the upstream JSON (or {inputs: {<pred_id>: ...}} with multiple predecessors)."
                }
            },
            "required": ["expression"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: TransformCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        apply_jq(&cfg.expression, input).map_err(NodeError::ExecutionFailed)
    }
}

fn apply_jq(program: &str, input: Value) -> Result<Value, String> {
    let mut defs = ParseCtx::new(Vec::new());
    defs.insert_natives(jaq_core::core());
    defs.insert_defs(jaq_std::std());

    let (parsed, errs) = jaq_parse::parse(program, jaq_parse::main());
    if !errs.is_empty() {
        return Err(format!("jq parse: {errs:?}"));
    }
    let parsed = parsed.ok_or_else(|| "jq parse: empty program".to_string())?;
    let filter = defs.compile(parsed);
    if !defs.errs.is_empty() {
        let messages: Vec<String> = defs.errs.iter().map(|(e, _span)| e.to_string()).collect();
        return Err(format!("jq compile: {}", messages.join("; ")));
    }

    let inputs = RcIter::new(core::iter::empty());
    let outputs: Vec<Val> = filter
        .run((Ctx::new([], &inputs), Val::from(input)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("jq runtime: {e}"))?;

    match outputs.len() {
        0 => Ok(Value::Null),
        1 => Ok(Value::from(outputs.into_iter().next().unwrap())),
        _ => Ok(Value::Array(outputs.into_iter().map(Value::from).collect())),
    }
}
