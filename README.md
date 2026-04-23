# Fortress Flow

**English** · [Deutsch](./README.de.md)

**Local-first AI workflow automation. One binary. Your data stays yours.**

Describe what you want in plain language. The built-in LLM planner turns your request into a runnable workflow. Watch it execute as a live graph. Everything — workflows, secrets, vector embeddings, run history — stays in a single SQLite file on your machine.

For anyone who wants to automate something: developers, self-hosters, agencies, creators, small businesses, researchers, hobbyists. If you'd rather keep your data off someone else's cloud, this is for you.

## Why Fortress Flow exists

The workflow-automation field is crowded but clustered. Cloud-first tools (n8n, Zapier, Make, Pipedream) are great at point-and-click automation, but hold your credentials in their cloud and charge per task. Self-hostable runtimes (Node-RED, Activepieces, Windmill, Kestra) give you control back, but were designed before LLMs went mainstream — AI is a node category bolted on, not the front door. LLM-first tools (Flowise, LangFlow, Dify) put chains and agents first, but don't ship the everyday primitives — cron, filewatch, sandboxed shell, webhooks with HMAC — that turn a prompt into a real automation.

Fortress Flow sits where those three clusters meet — intentionally:

- **Local-first.** One Rust binary binds to `127.0.0.1`. No cloud accounts, no phone-home. Workflows, secrets, vectors, logs — all in `~/.fortress-flow/data.db`.
- **LLM-native from day one.** The Planner is a first-class citizen: a sentence in, a validated DAG out. The runtime has dedicated nodes for chat, streaming tokens, and embeddings — not wrappers around an external chain framework.
- **General-purpose glue.** Cron, filewatch, HMAC-verified webhooks, and a sandboxed `shell.exec` that hooks up ffmpeg, pandoc, curl, `aws`, `gh` — whatever CLI you already trust. No 400-integration catalog to maintain, no separate services to run.
- **Single binary, one file.** Rust backend + React frontend embedded. SQLite for workflows, runs, credentials, and vectors. No Postgres, no Redis, no Kafka, no orchestrator — nothing to break at deploy time.

## Features

- **Chat-based Planner** — describe a workflow in one sentence, get a validated JSON DAG back. Works with any Ollama model.
- **Visual editor** — drag-and-drop DAG editor with a node palette grouped by category, a schema-driven config form per node kind, MiniJinja / jq / credential-aware widgets, undo/redo, and live run-status overlays during execution.
- **17 node types** across triggers (manual, cron, webhook with HMAC, filewatch, mail via IMAP), control flow (if / conditional branch), data (http.request, imap.fetch, transform/jq, template/Jinja, log), LLM (call, stream, embed), vector store (upsert, query), and shell (Docker-sandboxed with approval gate).
- **Local RAG** — built-in vector store (SQLite BLOB + cosine similarity in Rust). `llm.embed` via Ollama. Chat with your documents without sending them anywhere.
- **Encrypted credentials** — AES-256-GCM with a locally-generated master key. Secrets never hit disk in plaintext.
- **Autonomous triggers** — cron for schedules, webhooks with HMAC signature verification (GitHub, Stripe, Slack, Twilio style), filesystem watchers with glob filters, IMAP mailbox polling with UID-based exactly-once delivery.
- **Approval-gated shell** — every `shell.exec` prompts you for Run/Skip/Abort. Runs in a Docker container with no network by default, capped memory, PID limits.
- **Single binary** — Rust backend with the React frontend embedded via `rust-embed`. No separate processes, no orchestration, nothing to break at deploy time.

## Quick Start

### Prerequisites

- **Rust** (stable) for the build
- **Node 20+** for the frontend build
- **[Ollama](https://ollama.com)** running locally with at least one model. Recommended: `qwen3-coder:30b` for the planner, `nomic-embed-text` for RAG.
- **Docker** (only if you use `shell.exec` workflows)

### Install (macOS / Linux)

One-line install from a GitHub release — downloads the right binary, offers to install Ollama and pull the recommended model, flags if port 27489 is busy:

```sh
curl -fsSL https://raw.githubusercontent.com/conradBruchmann/fortress-flow/main/install.sh | bash
```

Override defaults with env vars: `FF_VERSION=v0.1.0`, `FF_INSTALL_DIR=~/.local/bin`, `FF_SKIP_DEPS=1`, `FF_NO_MODEL=1`. Read the script first if you're security-conscious: [`install.sh`](./install.sh).

Windows: installer script is planned — for now use the manual build below or grab a pre-built `.exe` from [Releases](https://github.com/conradBruchmann/fortress-flow/releases).

### Build from source

```sh
git clone https://github.com/conradBruchmann/fortress-flow.git
cd fortress-flow/frontend && npm install && npm run build && cd ..
cargo build --release
./target/release/fortress-flow
```

Then open <http://127.0.0.1:27489> in your browser.

### Your first workflow

1. In the **Chat-Planner**, type:
   > *"Ping https://httpbin.org/uuid every minute and log the response."*
2. Click **Plan**. A workflow JSON appears within seconds.
3. Click **↓ Load into RunPanel**, then **Save** to persist it.
4. Toggle the green dot to enable the cron schedule. The workflow now runs every minute, autonomously, forever.

Or pick one of the [example workflows](./examples) — from a daily Hacker News digest to a GitHub PR AI reviewer to a local RAG pipeline.

## How it works

Workflows are directed acyclic graphs of nodes. Each node has a `kind` (the type), an `id` (unique in the graph), and a `config` (kind-specific parameters). The runtime executes the DAG wave-by-wave — all nodes with in-degree zero run in parallel, then their successors, and so on.

A minimal example:

```json
{
  "name": "health-check",
  "nodes": [
    {"id": "tick", "kind": "trigger.cron", "config": {"expression": "*/5 * * * *"}},
    {"id": "ping", "kind": "http.request", "config": {"method": "GET", "url": "https://api.example.com/health"}},
    {"id": "log",  "kind": "log",          "config": {"message": "checked", "level": "info"}}
  ],
  "edges": [
    {"from": "tick", "to": "ping"},
    {"from": "ping", "to": "log"}
  ]
}
```

Runs stream events over a WebSocket: every node start, success, failure, log line, LLM token, or approval request shows up in real time in the UI.

## Example workflows

The [`examples/`](./examples) directory ships a curated set of workflows covering common automation patterns:

| # | What it does | Primitives used |
|---|---|---|
| 01 | Daily Hacker News digest | cron, http, llm.stream |
| 02 | Drop a PDF, AI classifies and sorts it | filewatch, shell (pdftotext), llm.call |
| 03 | GitHub PR review bot | webhook + HMAC, http, llm.call |
| 04 | Multi-endpoint health monitor with AI diagnosis | cron, http × N, transform, llm |
| 05 | Meeting recording → transcript → summary | filewatch, shell (whisper), llm.stream |
| 06 | Log anomaly detector with if-node gate | filewatch, shell, llm, if, log |
| 07 | Stripe / Mollie webhook → receipt email | webhook + HMAC, http, transform, template |
| 08 | Invoice OCR → accounting system POST | filewatch, shell (pdftotext), llm, http |
| 09a | Local RAG — ingest markdown docs | filewatch, shell, llm.embed, vector.upsert |
| 09b | Local RAG — chat with your docs | manual, llm.embed, vector.query, template, llm.stream |
| 10 | Security alert enrichment | webhook, llm, shell |
| 11 | n8n workflow importer — migrate existing n8n workflows | manual, llm.call, transform |
| 12 | Mail triage — IMAP-poll + LLM classify + if-gated alert | trigger.mail, llm.call, if, log |
| **13** | **Daily mail digest** — cron + imap.fetch + LLM summary + HTML report | cron, imap.fetch, llm.call, template, shell |

Each example has its own `README.md` with setup steps, required credentials, and what the expected output looks like.

## Tech stack

- **Backend**: Rust · Axum · Tokio · sqlx · notify · tokio-cron-scheduler · aes-gcm · hmac
- **Frontend**: React · TypeScript · Vite · Tailwind · [React Flow](https://reactflow.dev) · Dagre
- **LLM**: [Ollama](https://ollama.com) via HTTP
- **Vector store**: SQLite BLOB + in-Rust cosine similarity (no external service — works up to ~10⁵ vectors easily)
- **Embed**: the frontend ships inside the Rust binary via `rust-embed`

## Development

```sh
# Terminal 1 — backend
cargo run -p ff-server

# Terminal 2 — frontend dev server with hot-reload (proxies /api and /ws to :27489)
cd frontend && npm run dev   # http://localhost:27490
```

Useful environment variables:

- `FORTRESS_FLOW_BIND=127.0.0.1:27489` — override the bind address
- `FORTRESS_FLOW_DB=/tmp/x.db` — override the database path (master key lives alongside as `/tmp/x.master.key`)
- `RUST_LOG=ff_server=debug,info` — tracing verbosity
- `FF_OLLAMA_URL=http://127.0.0.1:11434` — Ollama base URL (point this at a remote GPU box if needed)
- `FF_OLLAMA_TIMEOUT_SECS=600` — per-request timeout for Ollama calls
- `FF_PLANNER_MAX_ATTEMPTS=3` — how often the planner retries with critic feedback before giving up (clamped to 1..=10)
- `FF_WS_BROADCAST_CAP=1024` — capacity of each run's WebSocket broadcast channel (clamped to 64..=65536; raise if a slow subscriber keeps dropping events)

## Backup & recovery

All of Fortress Flow's state lives in two files under `~/.fortress-flow/` (or wherever `FORTRESS_FLOW_DB` points):

- `data.db` — SQLite: workflows, runs, event history, vectors, and the encrypted credential ciphertext.
- `data.master.key` — 32-byte AES-256-GCM key, permission `0600`. Decrypts the credentials.

**You need both. Either one alone is worthless.** The key is *not* inside the DB — this is intentional (filesystem perms on the key file are a second layer of defense, and a stolen DB dump without the key leaks nothing). It also means: if you back up `data.db` but forget `data.master.key`, every stored credential is permanently unrecoverable on restore. There is no cloud escrow, no recovery phrase — local-first by design cuts both ways.

### Simple backup (stop the server briefly)

```sh
# Stop fortress-flow (Ctrl-C), then:
cp ~/.fortress-flow/data.db       /path/to/backup/
cp ~/.fortress-flow/data.master.key /path/to/backup/
# Restart fortress-flow.
```

Seconds of downtime. Works on Time Machine / Arq / any file-based backup too, *as long as the key is included in the backup set*.

### Hot backup (server keeps running)

SQLite has a built-in online backup that handles concurrent writers:

```sh
sqlite3 ~/.fortress-flow/data.db ".backup /path/to/backup/data.db"
cp ~/.fortress-flow/data.master.key /path/to/backup/
```

For continuous replication to a remote target (S3 / B2 / rsync over SSH), [Litestream](https://litestream.io) streams SQLite WAL pages live. The key still has to be copied separately — it's not part of the DB.

### Restoring

Put `data.db` and `data.master.key` back into `~/.fortress-flow/` (same permissions: `0600` on the key), start the binary. The server picks up where it left off: cron schedules re-arm, webhooks resume, mail pollers continue from their `last_uid`.

### What happens if the key is lost

Workflows, runs, and vectors are still readable — they're plaintext in the DB. Every `credentials` row becomes unreadable ciphertext. You re-create the master key on next start (a fresh one is generated automatically) and must re-enter each credential. No other state is lost.

## Status

Fortress Flow is pre-1.0. The primitives are stable (DAG runtime, planner, credentials, vector store, triggers, visual editor with drag-and-drop, input templating). The example library and documentation are actively being filled out.

Tracked-but-not-yet-fixed quirks are listed honestly in [`docs/KNOWN-ISSUES.md`](./docs/KNOWN-ISSUES.md). Performance baseline numbers from the Criterion benchmark suite live in [`docs/BENCHMARKS.md`](./docs/BENCHMARKS.md).

**Migration path.** `sqlx::migrate!` runs forward-only migrations at startup; schema additions get a new `000N_*.sql` file, existing migrations are never rewritten. A downgrade from version N+1 back to N after a migration ran is **not** supported by reversing migrations — restore the pre-upgrade `data.db` + `data.master.key` from your backup instead. The rationale (local-first, single-installation, no shared prod DB) is spelled out in [KNOWN-ISSUES.md](./docs/KNOWN-ISSUES.md#no-down-migrations).

If you hit a rough edge, file an issue — the project is young and receptive.

## Non-goals

Things Fortress Flow deliberately does **not** do — knowing this up front saves everyone time in PR discussions:

- **Multi-user authentication / role model.** Binds to `127.0.0.1` on purpose. One person, one machine, one `data.db`. If you want team access, put a reverse proxy with auth in front.
- **Cloud / managed deployment.** There is no hosted Fortress Flow, no "enterprise tier", no cloud sync. The product is the local binary. Self-hosting is fine (behind your own auth); our supported surface stays local-first.
- **Plugin marketplace or third-party executable code loading.** All 17 node kinds are in the binary and have been reviewed. We don't load untrusted code at runtime. A plugin system would need a proper capability model + sandbox; not worth the complexity before real demand.
- **Specialised vector index (HNSW / sqlite-vec) below ~100 k embeddings.** In-Rust brute-force cosine is plenty for personal-scale RAG and keeps the dependency graph small. See `docs/BENCHMARKS.md` for the numbers that would trigger a revisit.
- **Down-migrations.** Forward-only, backup-based rollback. See `docs/KNOWN-ISSUES.md#no-down-migrations` for the full rationale.
- **LLM providers other than Ollama** (OpenAI, Anthropic, etc.) as first-class. Local-first means data doesn't leave the machine by default. `FF_OLLAMA_URL` lets you point at a remote Ollama instance (e.g. a self-hosted GPU server), but we don't ship built-in wrappers around remote commercial APIs.

## License

**Apache License 2.0.** See [`LICENSE`](./LICENSE) for the full text.

In short: you're free to use, modify, and distribute Fortress Flow — commercially or not — as long as you preserve the copyright notice and document any significant changes you ship. Patent grant from contributors is included.

The name *Fortress Flow* and the related brand belong to BRUCHMANN [TEC] INNOVATION GMBH. If you maintain a public fork, please pick a different name to avoid user confusion.

## Made by

[BRUCHMANN [TEC] INNOVATION GMBH](mailto:conrad@bruchmann-tec.com)
