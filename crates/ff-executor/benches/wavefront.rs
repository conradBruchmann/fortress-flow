// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Wavefront-executor throughput with synthetic DAGs. Measures the
//! overhead of the scheduler itself — node-execution bodies are trivial
//! (`Ok(input)`) so the numbers are "how many wave transitions per
//! second does the scheduler manage." Tells us how far the runtime
//! scales before we need to look at per-wave batching or a different
//! execution model.
//!
//! Three shapes:
//!   - `chain`: N nodes in a strict A→B→C→… chain (N sequential waves).
//!   - `wide`:  1 root, N leaves (one wide wave of N parallel tasks).
//!   - `diamond_chain`: N diamonds stitched together (four waves each,
//!     stress test for resolve_outgoing / maybe_dispatch bookkeeping).

use async_trait::async_trait;
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use ff_core::{
    ApprovalRegistry, Edge, Node, NodeError, NodeRegistry, NodeSpec, RunCtx, RunEvent, Workflow,
};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Passthrough;
#[async_trait]
impl Node for Passthrough {
    fn kind(&self) -> &'static str {
        "bench.passthrough"
    }
    fn schema(&self) -> Value {
        json!({"type":"object","additionalProperties":true})
    }
    async fn execute(&self, _c: &Value, input: Value, _x: &RunCtx) -> Result<Value, NodeError> {
        Ok(input)
    }
}

fn make_registry() -> Arc<NodeRegistry> {
    let mut r = NodeRegistry::new();
    r.register(Passthrough);
    Arc::new(r)
}

fn chain(n: usize) -> Workflow {
    let nodes: Vec<NodeSpec> = (0..n)
        .map(|i| NodeSpec {
            id: format!("n{i}"),
            kind: "bench.passthrough".into(),
            config: json!({}),
        })
        .collect();
    let edges: Vec<Edge> = (0..n.saturating_sub(1))
        .map(|i| Edge {
            from: format!("n{i}"),
            to: format!("n{}", i + 1),
            branch: None,
        })
        .collect();
    Workflow {
        id: Uuid::new_v4(),
        name: "chain".into(),
        nodes,
        edges,
    }
}

fn wide(n: usize) -> Workflow {
    let mut nodes: Vec<NodeSpec> = vec![NodeSpec {
        id: "root".into(),
        kind: "bench.passthrough".into(),
        config: json!({}),
    }];
    nodes.extend((0..n).map(|i| NodeSpec {
        id: format!("leaf{i}"),
        kind: "bench.passthrough".into(),
        config: json!({}),
    }));
    let edges: Vec<Edge> = (0..n)
        .map(|i| Edge {
            from: "root".into(),
            to: format!("leaf{i}"),
            branch: None,
        })
        .collect();
    Workflow {
        id: Uuid::new_v4(),
        name: "wide".into(),
        nodes,
        edges,
    }
}

/// `n` diamonds chained end-to-end. Each diamond is `in → {a,b} → out`.
fn diamond_chain(n: usize) -> Workflow {
    let mut nodes = Vec::with_capacity(n * 3 + 1);
    let mut edges = Vec::new();
    nodes.push(NodeSpec {
        id: "start".into(),
        kind: "bench.passthrough".into(),
        config: json!({}),
    });
    let mut prev = "start".to_string();
    for i in 0..n {
        let a = format!("a{i}");
        let b = format!("b{i}");
        let out = format!("end{i}");
        for id in [&a, &b, &out] {
            nodes.push(NodeSpec {
                id: id.clone(),
                kind: "bench.passthrough".into(),
                config: json!({}),
            });
        }
        edges.push(Edge {
            from: prev.clone(),
            to: a.clone(),
            branch: None,
        });
        edges.push(Edge {
            from: prev.clone(),
            to: b.clone(),
            branch: None,
        });
        edges.push(Edge {
            from: a,
            to: out.clone(),
            branch: None,
        });
        edges.push(Edge {
            from: b,
            to: out.clone(),
            branch: None,
        });
        prev = out;
    }
    Workflow {
        id: Uuid::new_v4(),
        name: "diamond_chain".into(),
        nodes,
        edges,
    }
}

async fn run_to_completion(wf: Workflow, registry: Arc<NodeRegistry>) {
    let approvals = Arc::new(ApprovalRegistry::new());
    let (tx, mut rx) = mpsc::unbounded_channel::<RunEvent>();
    let _status = ff_executor::execute(
        &wf,
        Value::Null,
        Uuid::new_v4(),
        registry,
        approvals,
        tx,
        CancellationToken::new(),
    )
    .await;
    // Drain events; we're benchmarking the executor, not a consumer.
    while rx.recv().await.is_some() {}
}

fn make_rt() -> tokio::runtime::Runtime {
    // Current-thread runtime: lighter on RAM during bench loops and
    // entirely sufficient — our scheduler does its own `JoinSet` parallel
    // dispatch, it doesn't need a multi-threaded tokio executor to work.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn bench_chain(c: &mut Criterion) {
    let registry = make_registry();
    let rt = make_rt();
    let mut group = c.benchmark_group("executor/chain");
    for &n in &[10usize, 100, 1_000] {
        let wf = chain(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.to_async(&rt).iter(|| {
                let wf = wf.clone();
                let registry = registry.clone();
                async move { run_to_completion(wf, registry).await }
            });
        });
    }
    group.finish();
}

fn bench_wide(c: &mut Criterion) {
    let registry = make_registry();
    let rt = make_rt();
    let mut group = c.benchmark_group("executor/wide");
    for &n in &[10usize, 100, 1_000] {
        let wf = wide(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.to_async(&rt).iter(|| {
                let wf = wf.clone();
                let registry = registry.clone();
                async move { run_to_completion(wf, registry).await }
            });
        });
    }
    group.finish();
}

fn bench_diamond_chain(c: &mut Criterion) {
    let registry = make_registry();
    let rt = make_rt();
    let mut group = c.benchmark_group("executor/diamond_chain");
    // 20 diamonds = 80 nodes, 160 edges — enough to see fan-in bookkeeping cost.
    // Larger sizes were observed to OOM under criterion's many-iteration sampling:
    // the HashMap<(NodeId,NodeId), EdgeState> + per-iteration workflow clone
    // compound. That's a useful data point — see benchmarks README.
    for &n in &[10usize, 20] {
        let wf = diamond_chain(n);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.to_async(&rt).iter(|| {
                let wf = wf.clone();
                let registry = registry.clone();
                async move { run_to_completion(wf, registry).await }
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_chain, bench_wide, bench_diamond_chain);
criterion_main!(benches);
