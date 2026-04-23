// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! `if` — conditional branching.
//!
//! Evaluates a MiniJinja expression over the upstream input and returns
//! `{result: <bool>}`. Downstream edges with `branch: "true"` or
//! `branch: "false"` are followed or skipped by the executor based on that
//! result. Edges without a `branch` annotation are always followed, so an
//! `if` node can still fan out to unconditional side-effects (logging,
//! metrics) in parallel to the true/false legs.
//!
//! The expression is rendered with a `{% if … %}true{% else %}false{% endif %}`
//! wrapper if it doesn't already look like a Jinja block — that way simple
//! expressions like `status >= 500` work without the user having to remember
//! the `{{ }}` or `{% %}` syntax.

use async_trait::async_trait;
use ff_core::{templating, Node, NodeError, RunCtx};
use minijinja::{Environment, UndefinedBehavior};
use serde::Deserialize;
use serde_json::{json, Value};

pub struct IfNode;

#[derive(Deserialize)]
struct IfCfg {
    expression: String,
}

#[async_trait]
impl Node for IfNode {
    fn kind(&self) -> &'static str {
        "if"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Conditional branch (if)",
            "description": "Evaluates a MiniJinja expression over the upstream input. The output `{result: bool}` decides which downstream edges the executor follows — attach edges with `branch: \"true\"` and `branch: \"false\"` to fork. Examples: `status >= 500`, `inputs.detect.content != 'OK'`, `body.user.tier == 'enterprise'`.",
            "properties": {
                "expression": {
                    "type": "string",
                    "description": "MiniJinja expression. Truthy → follow `branch:\"true\"` edges; falsy → follow `branch:\"false\"` edges.",
                    "x-ff-widget": "jinja"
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
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: IfCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        let result = evaluate(&cfg.expression, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("condition: {e}")))?;
        ctx.log("debug", format!("if `{}` → {}", cfg.expression, result));
        Ok(json!({ "result": result, "expression": cfg.expression }))
    }
}

/// Evaluates a MiniJinja expression as a boolean. Accepts either a plain
/// expression (`status >= 500`) or an already-wrapped block
/// (`{% if foo %}true{% else %}false{% endif %}`).
fn evaluate(expression: &str, ctx: &Value) -> Result<bool, templating::TemplateError> {
    let wrapped = if expression.contains("{%") || expression.contains("{{") {
        expression.to_string()
    } else {
        format!("{{% if {expression} %}}true{{% else %}}false{{% endif %}}")
    };
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    let rendered = env
        .render_str(&wrapped, ctx)
        .map_err(|e| templating::TemplateError::Render(e.to_string()))?;
    Ok(rendered.trim().eq_ignore_ascii_case("true"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_comparison_true() {
        let ctx = json!({"status": 500});
        assert!(evaluate("status >= 500", &ctx).unwrap());
    }

    #[test]
    fn plain_comparison_false() {
        let ctx = json!({"status": 200});
        assert!(!evaluate("status >= 500", &ctx).unwrap());
    }

    #[test]
    fn nested_field() {
        let ctx = json!({"inputs": {"detect": {"content": "CRITICAL: disk full"}}});
        assert!(evaluate("inputs.detect.content != 'OK'", &ctx).unwrap());
    }

    #[test]
    fn already_wrapped_expression() {
        let ctx = json!({"x": 1});
        assert!(evaluate("{% if x == 1 %}true{% else %}false{% endif %}", &ctx).unwrap());
    }

    #[test]
    fn undefined_var_errors_loudly() {
        let ctx = json!({});
        assert!(evaluate("missing == 1", &ctx).is_err());
    }
}
