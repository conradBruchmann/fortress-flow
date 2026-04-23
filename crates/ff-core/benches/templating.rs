// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! MiniJinja throughput for the patterns that actually hit the hot path:
//! single-placeholder strings (the overwhelming majority), nested JSON
//! paths (used by almost every downstream node), and recursive rendering
//! over an object tree (`render_value` — what `http.request` calls on its
//! full `body`).

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use ff_core::templating::{render_string, render_value};
use serde_json::json;

fn simple_placeholder(c: &mut Criterion) {
    let ctx = json!({"name": "Ada"});
    c.bench_function("templating/render_string/simple_placeholder", |b| {
        b.iter(|| {
            let out = render_string(black_box("Hi {{ name }}"), black_box(&ctx)).unwrap();
            black_box(out);
        })
    });
}

fn passthrough_fast_path(c: &mut Criterion) {
    // Strings without `{{` short-circuit — this is the most common case.
    let ctx = json!({});
    c.bench_function("templating/render_string/fast_path_no_placeholder", |b| {
        b.iter(|| {
            let out = render_string(black_box("GET https://api.example.com/v1"), black_box(&ctx))
                .unwrap();
            black_box(out);
        })
    });
}

fn nested_path(c: &mut Criterion) {
    let ctx = json!({
        "inputs": {
            "fetch": {
                "body_json": { "user": { "id": 42, "email": "a@b.c" } }
            }
        }
    });
    c.bench_function("templating/render_string/nested_path", |b| {
        b.iter(|| {
            let out = render_string(
                black_box("user={{ inputs.fetch.body_json.user.id }} email={{ inputs.fetch.body_json.user.email }}"),
                black_box(&ctx),
            )
            .unwrap();
            black_box(out);
        })
    });
}

fn value_recursive(c: &mut Criterion) {
    // Realistic `http.request` body shape.
    let ctx = json!({
        "inputs": { "prev": { "url": "https://api.example.com", "token": "abc123" } }
    });
    let cfg = json!({
        "url": "{{ inputs.prev.url }}/users",
        "headers": {
            "Authorization": "Bearer {{ inputs.prev.token }}",
            "Accept": "application/json",
            "X-Request-Id": "static"
        },
        "body": {
            "filter": "active",
            "ref": "{{ inputs.prev.url }}"
        },
        "timeout_ms": 5000
    });
    c.bench_function("templating/render_value/http_body_shape", |b| {
        b.iter(|| {
            let out = render_value(black_box(&cfg), black_box(&ctx)).unwrap();
            black_box(out);
        })
    });
}

criterion_group!(
    benches,
    passthrough_fast_path,
    simple_placeholder,
    nested_path,
    value_recursive
);
criterion_main!(benches);
