# Architecture

A quick map of the system for anyone reading the code for the first time.

## Crate layout

| Crate | Role |
|---|---|
| `ff-core` | Domain types only: `Workflow`, `NodeSpec`, `Edge`, `Node` trait, `RunEvent`, `RunCtx`, `ApprovalRegistry`, `CredentialResolver` trait. No I/O, no tokio runtime assumptions beyond `mpsc` + `oneshot`. |
| `ff-executor` | DAG runtime. One public function, `execute()`, which runs a workflow wave-by-wave and emits events. |
| `ff-nodes` | Concrete `Node` implementations (`trigger.cron`, `http.request`, `shell.exec`, `llm.call`, `vector.query`, …). Assembled into a `NodeRegistry` via `default_registry(ollama, db, credentials)`. |
| `ff-ollama` | Thin HTTP client for Ollama. Exposes the `LlmClient` trait so the planner can be tested with a mock. |
| `ff-planner` | LLM-driven workflow generator. One function, `plan()`, which calls `LlmClient::chat_json`, validates the output against the registry's schemas, and retries up to 3× with the validation errors as feedback. |
| `ff-server` | The binary. Axum on `127.0.0.1:27489`, SQLite via sqlx, rust-embed for the frontend, WebSocket for live run events, scheduler for cron, file-watcher for filesystem triggers, AES-GCM-backed credential store. |

Frontend (`frontend/`) is Vite + React + Tailwind + React Flow. Built assets are embedded into the Rust binary via `rust-embed` at release-build time.

## Event flow

```
                                        .─────────────────────.
                                       (     HTTP / WS client   )
                                        `─────────┬───────────-'
                                                  │
                        ┌─────────────────────────┴──────────────────────────┐
                        │                     Axum router                     │
                        │ /api/workflows  /api/runs  /api/plan  /hook/..  /ws │
                        └────────┬──────────────────┬──────────────┬─────────┘
                                 │                  │              │
                     ┌───────────┘                  │              └───────────┐
                     ▼                              ▼                          ▼
            save_workflow                     create_run               ws handle_ws
                     │                              │                          │
                     │                              ▼                          │
                     │                       runs::start_run                   │
                     │                              │                          │
                     │    spawn_relay task ◀────────┤                          │
                     │            │                 │                          │
                     │            │                 ▼                          │
                     │            │           ff_executor::execute             │
                     │            │                 │                          │
                     │            │     mpsc<RunEvent> per run                 │
                     │            │◀────────────────┘                          │
                     │            │                                            │
                     │            │  persist-first:                            │
                     │            │   (1) INSERT run_events → rowid (seq)      │
                     │            │   (2) broadcast::send((seq, event))  ───── │
                     │            │                                          ▼ │
                     │            │                          subscribe ─────┐
                     ▼            │                          + dedup by seq  │
                 scheduler.sync   │                                          │
                 file_watcher.sync│                                          ▼
                                  │                                   live WS events
                                  │                                   to the browser
                                  ▼
                            runs row finalized
                            with output_json =
                            merged leaf outputs
```

The single invariant everything relies on: **producers persist before broadcasting**, and consumers **subscribe before snapshotting the DB cutoff**. That's what makes the WS late-subscriber + replay path exactly-once. See `tests/ws_resync.rs` for the pressure test, and `feedback_acceptable_race_anti_smell.md` in session memory for the story behind it.

## How triggers fire a run

| Trigger | Subsystem | Mechanism |
|---|---|---|
| manual | `POST /api/runs` | inline workflow or `workflow_id` reference |
| cron | `scheduler::Scheduler` | `tokio-cron-scheduler` jobs, reloaded from DB on every CRUD change |
| webhook | `api::webhook_handler` | `POST /hook/{workflow_id}/{token}` — constant-time token compare, optional HMAC verification against raw body bytes |
| filewatch | `file_watcher::FileWatcher` | `notify` + `notify-debouncer-mini`, one watcher per `trigger.filewatch` node, glob filter on filename |
| mail | `mail_poller::MailPoller` | One polling task per `trigger.mail` node. Sync `imap` crate wrapped in `spawn_blocking`; message dedup via UID + UIDVALIDITY tracked in `mail_trigger_state` — first poll re-baselines so existing inbox content doesn't flood; later polls deliver exactly-once across restarts |

Every path ultimately calls `runs::start_run(state, workflow, input, trigger_kind)`, which inserts the `runs` row, spawns the relay, and spawns `ff_executor::execute`.

## How nodes access shared services

Nodes are shared instances held in the `NodeRegistry` (one copy of `HttpRequestNode`, not one per run). Services the nodes need — the Ollama client, the SQLite pool, the credential resolver — are passed into `ff_nodes::default_registry(ollama, db, credentials)` and cloned into each node that requires them. `RunCtx` carries per-run state (run id, node id, cancellation token, event sender, approval registry) and is constructed fresh by the executor for every node execution.

## Storage

A single SQLite file at `~/.fortress-flow/data.db` (or wherever `FORTRESS_FLOW_DB` points). Tables:

- `workflows` — saved DAGs
- `runs` — one row per execution
- `run_events` — one row per emitted event, autoincrement rowid is the sequence number used for WS dedup
- `vectors` — RAG embeddings (f32 blobs + cosine similarity in Rust)
- `credentials` — AES-256-GCM ciphertext, key in `~/.fortress-flow/data.master.key` (perm `0600`)
- `mail_trigger_state` — per (workflow, node, folder) the highest IMAP UID the poller has already delivered, plus `UIDVALIDITY`. Updated after every successful poll to guarantee exactly-once run firing across restarts

Migrations run on every startup via `sqlx::migrate!`.

## Visual editor (frontend)

The `frontend/src/editor/` module is the drag-and-drop DAG editor. It is intentionally split so the state logic is framework-agnostic and unit-testable (no DOM, no React Flow in the tests).

| File | Role |
|---|---|
| `types.ts` | `EditorState`, `EditorAction`, `WorkflowJson`, `NodeState`, `EdgeState`, `Position`. |
| `reducer.ts` | Pure reducer + `serialize()` + `freshId()` + `hasPositions()`. Undo/redo is a 20-deep snapshot stack of `{nodes, edges}`; `MOVE_NODE` deliberately doesn't snapshot (drag thrash → noise). |
| `useWorkflowEditor.ts` | `useReducer` wrapper + memoized `actions` dispatcher. |
| `nodeCatalog.ts` | `/api/node-kinds` fetch + types (`NodeDescriptor`, `PropertySchema`). |
| `autoLayout.ts` | Dagre (LR) wrapper used the *first* time a workflow is loaded without `meta.positions`. |
| `NodePalette.tsx` | Left sidebar, kinds grouped by `NodeCategory`, HTML5-draggable items with MIME `application/x-fortress-node-kind`. |
| `EditorCanvas.tsx` | React Flow canvas, drop handler computes screen→flow coords and dispatches `ADD_NODE`. `locked` prop freezes interactions during a live run. |
| `ConfigPanel.tsx` | Schema-driven form. `widgetFor(name, prop)` picks an editor per property: `enum` → select, name/hint `credential` → CredentialPicker, `x-ff-widget: jinja/jq/json` → mono textarea, `type: bool/integer/number`, `format: uri`, fallback text. |
| `WorkflowEditor.tsx` | Assembles palette + canvas + config panel; two-way syncs with the parent-owned `wfText` string via a `lastSerializedRef` to avoid echo loops; runs Dagre once on load if positions are missing. |
| `styling.ts` | Shared palette colors and run-status border classes. |

Positions are persisted as `meta.positions: Record<id, {x,y}>` on the `Workflow` JSON. The planner and the backend validators ignore `meta`, so older workflows without positions remain compatible — they pick up a Dagre layout on first open.

Tests (`*.test.ts` run via `npm run test` → vitest): `reducer.test.ts` covers node/edge ops + undo/redo + round-trip; `ConfigPanel.test.ts` covers the widget-decision table. No DOM tests.

## Design decisions at a glance

Why the code looks the way it looks. Each decision is a trade-off; this table records the chosen side and the reason, so reviewers don't have to re-litigate the same discussions.

| Decision | Chosen | Rationale |
|---|---|---|
| **LLM backend** | Ollama only (first-class) | Local-first means data doesn't leave the machine. `FF_OLLAMA_URL` allows pointing at a remote Ollama (e.g. self-hosted GPU box) without breaking the promise. |
| **State store** | SQLite, single file | Backup = `cp`, restore = `cp`-back. Zero DB-admin. No Postgres/Redis/Kafka. Embedded extensions (sqlite-vec) avoided to keep the binary standalone. |
| **Vector index** | Brute-force cosine in-Rust | Linear O(n) is predictable; 100 k × 768-dim ≈ 43 ms is comfortable for interactive RAG. Revisit at ~500 k embeddings. |
| **Templating engine** | MiniJinja (strict undefined) | Jinja2 syntax is widely known; strict-undefined catches typos early. Fast-path for strings without `{{` bypasses the engine entirely. |
| **Branching semantics** | AND (all incoming edges active) | An `if:true` edge that skips should gate its successor reliably, even if the successor has other unconditional incoming. OR-semantics surprises users in 80 % of cases. |
| **Event delivery** | Persist-first, then broadcast, dedup by seq | Exactly-once for late subscribers; WS resync test (`tests/ws_resync.rs`) is the pressure test. |
| **Auth** | None, bind to 127.0.0.1 | Single-user model by design. Multi-user + auth would 10× the code for a use-case that reverse-proxies already solve. |
| **Credentials** | AES-256-GCM, key file alongside DB (not inside) | Defense-in-depth — stolen DB dump without key leaks nothing. Master-key loss is explicitly documented in the backup section. |
| **Shell execution** | Docker-sandboxed, approval-gated | Running arbitrary commands on the host is a supply-chain liability. Sandbox + per-call approval keeps the attack surface minimal. |
| **Licence** | Apache 2.0 | Adoption-friendly at pre-1.0. AGPL would scare off commercial contributors without solving a real problem for a locally-installed binary. Trademark unregistered; fork policy requested in the README. |
| **i18n** | Custom React context + JSON dicts | `i18next` is ~40 kB gzipped for features we don't need. ~60 keys × 7 locales is small enough to hand-roll. |
| **Edge bookkeeping** | `HashMap<(NodeId, NodeId), EdgeState>` | Simple to reason about, adequate up to the scales we've benched. See `docs/BENCHMARKS.md` for the point where this hurts. |
| **Executor model** | Wavefront with full node outputs (no streaming between nodes) | Every node has a complete input and produces a complete output that can be inspected as JSON. Streaming between nodes would break observability. `llm.stream` streams to events, not to downstream nodes. |
| **Migrations** | Forward-only (`sqlx::migrate!`) | Local-first, single-installation, no shared prod DB. Rollback = restore backup. See `docs/KNOWN-ISSUES.md#no-down-migrations`. |
| **Plugin system** | None — all nodes compiled in | Trust + capability model + sandbox would be its own project. Revisit when the compiled node set demonstrably can't meet a real use-case. |
