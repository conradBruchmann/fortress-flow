# 13 — Daily Mail Digest

Every morning at 07:00, batch-fetch the last 24 hours of inbox via IMAP, ask the local LLM for an „ACTION REQUIRED / FOR INFORMATION" digest, and drop an HTML report onto disk. Great companion to the `12-mail-triage` per-message workflow: triage catches the urgent few as they arrive, the digest gives you a quiet morning overview.

## Flow

```
trigger.cron (0 7 * * *)
     ↓
imap.fetch (since=24h, limit=50)     ← batch read, not per-message
     ↓
llm.call  → two-column digest (action / info)
     ↓
template  → HTML report
     ↓
shell.exec → write /tmp/mail-digest/<date>.html
```

Three fan-in edges feed the `template` node — the firing time (for the report header), the message count, and the LLM summary body.

## Setup

1. **IMAP credential** — same as example 12:
   ```bash
   curl -X POST http://127.0.0.1:27489/api/credentials \
     -H 'Content-Type: application/json' \
     -d '{"name":"mail_basic","kind":"basic","data":{"username":"you@example.com","password":"app-specific-password"}}'
   ```
2. **Host** — edit `fetch_inbox.config.host` to your provider (`imap.gmail.com`, `outlook.office365.com`, etc.).
3. **Narrow the scope** — out of the box the digest covers every mail in the inbox from the last 24h. Add `"from": "boss@, customer@"` (substring match) to `fetch_inbox.config` to constrain to senders you care about.
4. **Schedule** — default `0 7 * * *` = every day at 07:00 server local time. Adjust if you're a night owl.
5. **Load & enable** the workflow.

## Where the report lands

`/tmp/mail-digest/YYYY-MM-DD.html`. To persist elsewhere:
- Point the `shell.exec.command` at a host-mounted path (requires the sandbox volume-mount feature — post-launch roadmap). Until then, a sidecar process can copy the file out of the container.
- Or replace `write_report` with an `http.request` POST to your own file-server / gist API / whatever.

## Why a cron + batch vs. the per-message trigger.mail

| | `trigger.mail` (example 12) | `imap.fetch` (this one) |
|---|---|---|
| Cadence | per incoming message | on schedule |
| Batch context | one message at a time | up to `limit` messages |
| Typical use | alerting, auto-routing | reporting, summaries |
| State | tracks last_uid across restarts | stateless — `since` scopes |

They complement each other. Running both against the same mailbox is fine; `imap.fetch` doesn't touch `mail_trigger_state`.

## Sample-data note

`imap.fetch` is a real IMAP client — there's no mock fixture. To preview the workflow without a live mailbox, swap `fetch_inbox` for a `transform` node that emits a canned `messages` array:

```json
{
  "id": "fetch_inbox",
  "kind": "transform",
  "config": {
    "expression": "{ count: 2, messages: [{from:\"a@x.com\",subject:\"hi\",body_text:\"hello\"},{from:\"b@y.com\",subject:\"fyi\",body_text:\"newsletter\"}] }"
  }
}
```

Everything downstream keeps working; re-swap once your credentials are in place.
