# Benchmarks

Criterion-based micro-benchmarks for the hot paths. Run with:

```sh
cargo bench --workspace
```

Individual suites:

```sh
cargo bench -p ff-executor --bench wavefront    # scheduler overhead
cargo bench -p ff-core     --bench templating   # MiniJinja throughput
cargo bench -p ff-core     --bench cosine       # vector-store search
```

Results land in `target/criterion/<group>/<bench>/report/index.html` as interactive HTML reports.

## Baseline (Apple M-series, Rust 1.80 release profile)

Rough numbers — useful for spotting regressions, not for claims about absolute performance. Your hardware will differ; Linux on x86_64 is typically 1.5-3× slower than Apple Silicon for tokio-heavy workloads.

### Executor / scheduler

| Workload | N | Median time | Notes |
|---|---:|---:|---|
| `chain` (N nodes in a sequential chain) | 10 | ~350 µs | |
| `chain` | 100 | 3.4 ms | ~34 µs per node, per wave |
| `chain` | 1000 | 392 ms | Linear; scheduler overhead dominates at this depth |
| `wide` (1 root + N parallel leaves) | 10 | 39 µs | |
| `wide` | 100 | 227 µs | |
| `wide` | 1000 | 2.3 ms | One wave; fan-out is cheap |
| `diamond_chain` (N diamonds stitched end-to-end) | 10 | 7.2 ms | 41 nodes, 40 edges, bookkeeping-heavy |
| `diamond_chain` | 20 | ~15 ms | |

**Observations.**
- `wide` scales roughly linearly with node count — each leaf adds a `JoinSet::spawn` + channel send. Scheduler overhead is flat per node.
- `chain` costs ~34 µs per hop because each wave consumes a full `JoinSet` lifecycle. Workflows with 10-20 sequential hops — our typical shape — run in sub-millisecond scheduler time.
- `diamond_chain` was observed to OOM under criterion's many-iteration sampling at N≥25. The cause is the combination of `HashMap<(NodeId, NodeId), EdgeState>` plus per-iteration workflow clones plus criterion's 100-sample default. Real workloads don't iterate thousands of times per second against the same DAG, so this doesn't surface in production — but it's a signal that the edge-bookkeeping data structures would benefit from being merged into a single `Vec<Edge>` with state packed inline once the DAG depth regularly exceeds ~100 nodes.

### MiniJinja templating

| Bench | Median time |
|---|---:|
| `render_string/fast_path_no_placeholder` | ~38 ns (short-circuit) |
| `render_string/simple_placeholder` | 645 ns |
| `render_string/nested_path` (two field lookups) | 1.6 µs |
| `render_value/http_body_shape` (url + 3 header values + 1 body field) | 3.5 µs |

**Observations.**
- A full `http.request` config-render costs ~3.5 µs. Templating is not a hot path cost.
- The fast-path for strings without `{{` saves an order of magnitude vs. the engine — worth keeping.

### Vector cosine similarity

| Corpus size | Median search time | Queries/sec |
|---:|---:|---:|
| 1 000 × 768-dim | 428 µs | ~2 300 |
| 10 000 × 768-dim | 4.3 ms | ~230 |
| 100 000 × 768-dim | 43 ms | ~23 |

**Observations.**
- Linear O(n) — predictable, expected for a scan-all approach. No ANN index yet.
- 100 k embeddings at 43 ms is comfortable for interactive RAG (queries happen per-user-input, not per-run).
- Beyond ~500 k embeddings, switch to `sqlite-vec` or an HNSW index (`hnsw_rs`). Below that, the scan approach keeps the dependency surface lean and the code readable.

## Running against a regression

The usual flow:

```sh
git switch main
cargo bench -p ff-executor --bench wavefront -- --save-baseline main
git switch your-branch
cargo bench -p ff-executor --bench wavefront -- --baseline main
```

Criterion reports a `% change` per bench and refuses to call it a regression unless the change is outside the noise threshold. Good enough for CI gates if we ever add them — not critical for a local-first pre-1.0 project, so not wired into `.github/workflows/ci.yml`.

## What we deliberately don't benchmark

- **End-to-end run throughput with real Ollama calls** — dominated by the LLM, not our code.
- **WebSocket event fanout under N subscribers** — intentionally kept simple (per-run broadcast channel), no need to micro-optimize until someone has 100+ concurrent browser tabs on one run.
- **SQLite write throughput** — sqlx + WAL + SSD is fast enough; not our bottleneck.
- **Ollama client latency** — Ollama's own benchmarks are authoritative.

These are all workloads where our code is a thin layer over a mature component. Spending bench budget there shows nothing useful.
