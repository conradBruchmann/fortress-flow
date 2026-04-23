// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Shared MiniJinja rendering for node configs.
//!
//! Nodes that accept user-facing string fields (`http.request.url`,
//! `shell.exec.command`, `log.message`, …) pass those strings through
//! [`render_string`] or [`render_value`] so authors can reference upstream
//! data — for example `https://api.example.com/users/{{ inputs.fetch.body_json.user_id }}`.
//!
//! Design notes:
//! - `undefined_behavior = Strict`: referencing a missing variable is an
//!   error, not a silent empty string. Typos fail loudly.
//! - Strings without `{{` short-circuit: a literal like `"GET"` is returned
//!   unchanged without ever touching the template engine.
//! - [`render_value`] walks objects and arrays recursively so a node can
//!   hand over an entire sub-tree (e.g. `headers`) in one call.

use minijinja::{Environment, UndefinedBehavior};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TemplateError {
    #[error("template render failed: {0}")]
    Render(String),
}

/// Renders a single template string against `ctx`. If the string contains no
/// `{{` delimiter, it is returned verbatim — no engine invocation.
pub fn render_string(template: &str, ctx: &Value) -> Result<String, TemplateError> {
    if !template.contains("{{") && !template.contains("{%") {
        return Ok(template.to_string());
    }
    let mut env = Environment::new();
    env.set_undefined_behavior(UndefinedBehavior::Strict);
    env.render_str(template, ctx)
        .map_err(|e| TemplateError::Render(e.to_string()))
}

/// Recursively renders every string leaf inside `value` against `ctx`.
///
/// Objects and arrays are walked in place; numbers, booleans, and nulls are
/// cloned unchanged. Use this when a node wants to template multiple fields
/// at once (e.g. every header value plus a URL plus a body string).
pub fn render_value(value: &Value, ctx: &Value) -> Result<Value, TemplateError> {
    match value {
        Value::String(s) => render_string(s, ctx).map(Value::String),
        Value::Array(items) => items
            .iter()
            .map(|v| render_value(v, ctx))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(k.clone(), render_value(v, ctx)?);
            }
            Ok(Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn string_without_delimiter_is_passthrough() {
        let ctx = json!({});
        assert_eq!(render_string("GET", &ctx).unwrap(), "GET");
    }

    #[test]
    fn renders_simple_placeholder() {
        let ctx = json!({"name": "Ada"});
        assert_eq!(render_string("Hi {{ name }}", &ctx).unwrap(), "Hi Ada");
    }

    #[test]
    fn nested_path_from_upstream_node() {
        let ctx = json!({"inputs": {"fetch": {"body_json": {"id": 42}}}});
        let out = render_string("id={{ inputs.fetch.body_json.id }}", &ctx).unwrap();
        assert_eq!(out, "id=42");
    }

    #[test]
    fn strict_undefined_is_error() {
        let ctx = json!({});
        // The invariant is: referencing an undefined variable must error, not
        // render to an empty string. Exact message format is MiniJinja's.
        assert!(render_string("{{ missing }}", &ctx).is_err());
    }

    #[test]
    fn filters_work() {
        let ctx = json!({"name": "ada"});
        assert_eq!(render_string("{{ name | upper }}", &ctx).unwrap(), "ADA");
    }

    #[test]
    fn render_value_walks_objects() {
        let ctx = json!({"host": "api.example.com", "token": "abc"});
        let cfg = json!({
            "url": "https://{{ host }}/v1/users",
            "headers": {
                "Authorization": "Bearer {{ token }}",
                "Accept": "application/json"
            },
            "timeout_ms": 5000
        });
        let out = render_value(&cfg, &ctx).unwrap();
        assert_eq!(
            out,
            json!({
                "url": "https://api.example.com/v1/users",
                "headers": {
                    "Authorization": "Bearer abc",
                    "Accept": "application/json"
                },
                "timeout_ms": 5000
            })
        );
    }

    #[test]
    fn render_value_walks_arrays() {
        let ctx = json!({"a": "A", "b": "B"});
        let cfg = json!(["{{ a }}", "literal", "{{ b }}"]);
        let out = render_value(&cfg, &ctx).unwrap();
        assert_eq!(out, json!(["A", "literal", "B"]));
    }

    #[test]
    fn render_value_preserves_numbers_and_bools() {
        let ctx = json!({});
        let cfg = json!({"count": 7, "enabled": true, "ratio": 0.5, "name": "x"});
        let out = render_value(&cfg, &ctx).unwrap();
        assert_eq!(out, cfg);
    }
}
