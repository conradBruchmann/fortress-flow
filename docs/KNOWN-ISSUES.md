# Known Issues

Tracked-but-not-yet-fixed quirks. Each entry documents the issue, why it isn't fixed yet, and what would trigger us to act. Keep it honest — not every wart needs an issue tracker when the rationale is stable.

## imap-proto: future-incompat warning

**Observed during** `cargo build` of `ff-server` (whenever the IMAP code path is touched):

```
warning: the following packages contain code that will be rejected by a
future version of Rust: imap-proto v0.10.2
```

**What this means.** The upstream `imap-proto` crate (a transitive dependency of both the `imap` crate and `async-imap`) uses a Rust pattern that the compiler will eventually stop accepting. "Future version" is not "next release" — historically such warnings have a 6-18 month grace period before the compiler hard-breaks.

**Why we haven't fixed it.** `imap-proto` is maintained upstream; we don't own the fix. Swapping to a different IMAP crate family would be a large diff for a preemptive mitigation. The current state is safe until either (a) we pick a new Rust toolchain that finally hard-rejects the pattern, or (b) we see the warning escalate to a deprecation error in the next toolchain release.

**What would trigger action.**
- The warning starts breaking `cargo clippy -D warnings` in a released Rust version.
- Or the user-visible behavior of `trigger.mail` / `imap.fetch` regresses (unlikely; the warning is about internal codegen).

**Mitigation plan when it triggers.** Three options in order of cost:
1. Pin `imap-proto` in our workspace `Cargo.toml` to a version that includes the upstream fix (if one has shipped).
2. Fork the crate, cherry-pick the fix, point our `[patch.crates-io]` at the fork.
3. Swap `imap` for `async-imap` (tokio-native, different dependency graph). Higher effort, different surface.

**Watch for upstream fix:** <https://github.com/djc/tokio-imap> — the source of `imap-proto`.

## Vite bundle is larger than the 500 kB advisory

`npm run build` emits:

```
dist/assets/index-*.js  509.42 kB │ gzip: 163.67 kB
(!) Some chunks are larger than 500 kB after minification.
```

**What this means.** The initial JS bundle exceeds Vite's default warning threshold. The heavy payload is `@xyflow/react` + `dagre` + React itself.

**Why it isn't urgent.** Fortress Flow is a local-first tool on `127.0.0.1`. The bundle ships once from the Rust binary via `rust-embed` and sits in the user's local browser cache. It isn't downloaded across the wire repeatedly. For a cloud-deployed SPA the advisory would be a real concern; for us it's discipline more than performance.

**Planned fix.** Code-split the editor subtree via `React.lazy(() => import('./editor/WorkflowEditor'))` + Suspense. Cuts the initial bundle roughly in half. Estimated 30 min of work, scheduled post-launch.

## No down-migrations

`sqlx::migrate!` is forward-only. Each of `0001_init.sql` .. `0004_mail_triggers.sql` is idempotent-up, but there is no `0001_down.sql`.

**Why this is intentional — not a gap.** Fortress Flow is local-first: each installation owns its own `~/.fortress-flow/data.db`. There is no shared production database across tenants, no read-replica that needs rolling back, no coordinated downgrade procedure. Down-migrations are an enterprise pattern that grew from the realities of Postgres clusters with 50+ developers — the context doesn't match here.

**What the user should do instead.** See the [Backup & recovery](../README.md#backup--recovery) section. A fresh `data.db` + `data.master.key` copy before an upgrade gives you a perfect rollback point. Rolling back = stop the new binary, restore the files, start the previous binary.

**Migration-path guarantees we *do* provide.**
- A new version of Fortress Flow never changes the meaning of an existing migration. Schema additions get a new `000N_*.sql`; columns don't get silently renamed.
- A new version that requires a schema change documents it in the release notes and in the `CHANGELOG`.
- A downgrade from version N+1 to version N after an N→N+1 migration ran is **not** supported (older binary won't recognize the added tables). Use the backup.

## Plaintext IMAP not supported

Both `trigger.mail` and `imap.fetch` require `tls: true` (implicit TLS on port 993). STARTTLS (start plaintext on 143, upgrade) and raw plaintext are rejected with a clear error.

**Why.** The sync `imap` crate's API for STARTTLS is awkward to wrap around our `spawn_blocking` pattern, and plaintext IMAP on the open internet is a non-starter. For local test servers we accept the limitation.

**Planned fix.** Either add a STARTTLS code path alongside the `imap::connect` call, or migrate to `async-imap` (see also the imap-proto note above). Low priority — most mailbox providers require implicit TLS anyway.
