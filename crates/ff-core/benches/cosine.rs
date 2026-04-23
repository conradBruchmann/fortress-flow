// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! Cosine-similarity throughput — the core of the built-in vector store.
//! Measures a full top-k scan over a corpus, which is how `vector.query`
//! implements search today (no ANN index yet). Results tell us where the
//! point is that we'd need to consider sqlite-vec or hnsw.
//!
//! The cosine function mirrors the one in `ff_nodes::vector` — kept local
//! so the benchmark doesn't depend on ff-nodes (which pulls in async,
//! sqlx, reqwest, Ollama).

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};

const DIMS: usize = 768; // typical for `nomic-embed-text`

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        return 0.0;
    }
    dot / (na.sqrt() * nb.sqrt())
}

fn make_corpus(n: usize, dims: usize) -> Vec<Vec<f32>> {
    // Deterministic pseudo-random: linear congruential feed. We don't need
    // cryptographic quality — just "looks like real embeddings" (small,
    // bounded, centered near 0).
    let mut state: u64 = 0xdead_beef;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let mut v = Vec::with_capacity(dims);
        for _ in 0..dims {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let f = ((state >> 33) as f32 / u32::MAX as f32) - 0.5;
            v.push(f);
        }
        out.push(v);
    }
    out
}

fn scan_topk(c: &mut Criterion) {
    let query = make_corpus(1, DIMS).into_iter().next().unwrap();
    let mut group = c.benchmark_group("cosine/scan_topk");
    for &n in &[1_000usize, 10_000, 100_000] {
        let corpus = make_corpus(n, DIMS);
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, _| {
            b.iter(|| {
                let mut scores: Vec<(f32, usize)> = corpus
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (cosine_similarity(black_box(&query), v), i))
                    .collect();
                scores.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                scores.truncate(5);
                black_box(scores);
            })
        });
    }
    group.finish();
}

criterion_group!(benches, scan_topk);
criterion_main!(benches);
