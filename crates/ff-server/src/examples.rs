// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Serves the curated workflow gallery. Each example lives under
//! `examples/<slug>/` in the repo and is embedded into the binary via
//! `rust-embed`. Metadata (title, tagline, audience, primitives, trigger)
//! comes from `examples/catalog.json`; `workflow.json` and `README.md`
//! are served as-is.
//!
//! Endpoints:
//!   - `GET /api/examples`           → catalog list (metadata only)
//!   - `GET /api/examples/{slug}`    → `{ meta, workflow, readme }`

use axum::{
    extract::Path,
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use rust_embed::RustEmbed;
use serde_json::{json, Value};

#[derive(RustEmbed)]
#[folder = "../../examples/"]
struct Examples;

/// `GET /api/examples` — list the catalog for the gallery view.
pub async fn list() -> Response {
    match read_catalog() {
        Some(v) => Json(json!({ "examples": v })).into_response(),
        None => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "catalog missing from binary" })),
        )
            .into_response(),
    }
}

/// `GET /api/examples/{slug}` — workflow body + README for a single example.
pub async fn get(Path(slug): Path<String>) -> Response {
    // Defense against path traversal — slug must be a plain directory name.
    if !slug
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid slug" })),
        )
            .into_response();
    }

    let Some(catalog) = read_catalog() else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "catalog missing" })),
        )
            .into_response();
    };
    let Some(meta) = catalog
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|e| e.get("slug").and_then(Value::as_str) == Some(&slug))
        })
        .cloned()
    else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "unknown example" })),
        )
            .into_response();
    };

    let wf_path = format!("{slug}/workflow.json");
    let Some(wf_bytes) = Examples::get(&wf_path) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "workflow.json missing" })),
        )
            .into_response();
    };
    let workflow: Value = match serde_json::from_slice(&wf_bytes.data) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("corrupt workflow.json: {e}") })),
            )
                .into_response()
        }
    };

    let readme = Examples::get(&format!("{slug}/README.md"))
        .map(|f| String::from_utf8_lossy(&f.data).into_owned())
        .unwrap_or_default();

    Json(json!({
        "meta": meta,
        "workflow": workflow,
        "readme": readme,
    }))
    .into_response()
}

fn read_catalog() -> Option<Value> {
    let raw = Examples::get("catalog.json")?;
    serde_json::from_slice::<Value>(&raw.data).ok()
}
