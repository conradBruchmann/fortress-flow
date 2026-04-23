# 12 — Mail Triage

An IMAP-polled mailbox where every new message is classified by the local LLM as `urgent`, `info`, or `spam` — and the `urgent` ones are logged loudly via a conditional branch. All of it happens on your machine: the IMAP polling, the classification, the routing. No cloud account ever sees the message body.

## Flow

```
trigger.mail (IMAP-poll, every 120s)
     ↓
llm.call → classify into: urgent / info / spam
     ↓
if (inputs.classify.content | lower == 'urgent')
     ├── true  → log(level=warn)   ⚠ URGENT …
     └── false → log(level=info)   routine, {{ classification }}, …
```

The `alert_urgent` and `log_routine` nodes both fan-in edges from `inbox` (for subject / from / uid) and `classify` (for the classification text), plus the branch edge from `is_urgent` that gates which one actually runs under AND semantics.

## Setup

1. **Credential** — add your mailbox username + password as a Basic credential. For Gmail / Outlook / Fastmail use an app-specific password, not your account password.
   ```bash
   curl -X POST http://127.0.0.1:27489/api/credentials \
     -H 'Content-Type: application/json' \
     -d '{"name":"mail_basic","kind":"basic","data":{"username":"you@example.com","password":"app-specific-password"}}'
   ```
2. **Host / folder** — edit `inbox.config.host` to your IMAP server. Common values:
   - Fastmail: `imap.fastmail.com`
   - Gmail: `imap.gmail.com` (needs an app password + IMAP enabled in settings)
   - Outlook / Microsoft 365: `outlook.office365.com`
   - Self-hosted (Mailcow / Stalwart / …): whatever your server publishes.
3. **Load** `workflow.json`, save, enable. The server spawns one poller task per mail trigger on the next CRUD sync.

## First-run behavior

On the very first poll the server **does not** deliver existing mail as workflow runs — that would flood you with history. Instead it records the current max UID as "already seen". Every subsequent poll delivers only messages strictly newer than that baseline.

If the server changes `UIDVALIDITY` (rare — usually mailbox rebuild or migration), the poller re-baselines automatically so you don't get duplicates.

## Credential safety

The password is AES-256-GCM encrypted at rest via the credential store, loaded into memory only at resolve time, and never written to a log. For mail accounts: **use an app-specific password**. Don't use your actual account password even for a self-hosted server — you don't want a local crash dump to leak it.

## Tuning

- **Classification accuracy** — `qwen3-coder:30b` is overkill for a one-word triage. For lower latency try `qwen2.5:7b` or similar small model.
- **Poll interval** — `120` (2 min) is a reasonable default. Some providers rate-limit aggressively; if you see `imap connect` errors, bump to `300`.
- **Long bodies** — the template truncates the body to 1500 chars before sending to the LLM to keep context windows small and latency low. Adjust `truncate(…)` in the prompt.

## Scaling up

Swap the `log` nodes for real actions with the same fan-in pattern:
- **urgent** → `http.request` POST to Slack / PagerDuty / your phone via Signal API
- **spam** → `shell.exec` that moves the message to a Junk folder (via an IMAP CLI like `mbsync` / `imap-expunge`, which needs the host-volume feature for `shell.exec` — pending)
- **info** → `vector.upsert` to an "inbox archive" store, queryable via example 09b
