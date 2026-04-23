# Contributing to Fortress Flow

Thanks for your interest. A few notes that save everyone time.

## Before you write code

- For small fixes (typo, obvious bug, tighter docs), just open a PR.
- For anything that changes public behavior — a new node kind, a schema change, a new API route, a new UI panel — open an issue or Discussion first so we can agree on the shape before you invest time.
- Look for issues tagged `good first issue` — they're scoped to roughly 1–2 hours of work and don't require deep familiarity with the DAG runtime.

## Local setup

```sh
git clone https://github.com/conradBruchmann/fortress-flow.git
cd fortress-flow
cd frontend && npm install && cd ..
cargo build
```

Run the dev stack:

```sh
# Terminal 1 — backend with tracing
RUST_LOG=info,ff_server=debug cargo run -p ff-server

# Terminal 2 — frontend dev server, proxies /api and /ws to :27489
cd frontend && npm run dev   # opens http://localhost:27490
```

## The gates your PR must pass

CI runs all four of these. Running them locally first is faster than round-tripping through GitHub:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd frontend && npm run build && npm run test
```

## Style

- **Rust**: default rustfmt, no `#[allow(clippy::…)]` without a one-line comment explaining why. Prefer `thiserror` for library errors, `anyhow` for binary errors. Use `sqlx::query` with `.bind()` (parameterized).
- **TypeScript**: match the existing terse-but-readable style in `frontend/src`. No `any`. Prefer `type` aliases over `interface` for simple shapes.
- **Comments**: explain *why*, not *what*. English across the codebase.
- **Commit messages**: conventional commits (`feat:`, `fix:`, `refactor:`, `docs:`, `test:`, …). One commit per logical change.

## Tests

- Executor / core runtime changes: add or update an integration test in `crates/ff-executor/tests/`.
- Planner prompt changes: update `crates/ff-planner/tests/regression.rs` with a canned-response case covering the scenario.
- WebSocket resync / persistence changes: touch `crates/ff-server/tests/ws_resync.rs`.

Untested behavior in these three files is a blocker on merge.

## Adding a new node kind

1. Create `crates/ff-nodes/src/<name>.rs` implementing the `Node` trait from `ff-core`.
2. Register it in `crates/ff-nodes/src/lib.rs` inside `default_registry()`.
3. Add at least one usable example in `examples/` with a short README.
4. If the node surfaces user-visible UI strings, add translation keys to all files in `frontend/src/i18n/locales/`.

## License

By contributing, you agree that your changes are released under the Apache License 2.0 (the project's license). See `LICENSE`.
