# 04 — Health Monitor with AI Diagnosis

Every five minutes, ping N endpoints in parallel. Collect all status codes into a single JSON structure. If anything's off, an LLM names the likely culprit in one sentence. Graph view shows all three HTTP nodes lighting up simultaneously — the wavefront runtime in action.

## Flow

```
trigger.cron (*/5 * * * *)
     ↓      ↘       ↘
http (api)  http (db)  http (queue)       ← all three run in parallel
     ↓      ↙       ↙
transform → .inputs | to_entries | ... → [{endpoint, status, healthy}]
     ↓
llm.call → "OK" or a diagnosis
     ↓
log
```

## Setup

1. Replace the three `http.request.url` fields with your actual endpoints.
2. Load and save the workflow, enable the cron schedule. Your first run fires at the next five-minute boundary.

## What the graph looks like

On a healthy tick, the three HTTP nodes all turn emerald within a second of each other (that's the parallel wavefront). `transform` runs next, then `diagnose`, then `log`. Total time typically 2–5s.

On a failure, `diagnose` streams 2–3 sentences like:
> `db.example.com/ping` returned 502. Most likely the database connection pool is exhausted; check `pool.max_connections` and active queries.

## Scale it up

Add more endpoints: just add a new `http.request` node, a new edge from `every_5_min`, and a new edge into `collect`. `transform` handles the list automatically via `.inputs | to_entries`.

## Wiring up alerts

The workflow logs the diagnosis; routing it to a pager is one extra node. Templating makes this direct now:

- **Slack** — add an `http.request` POST to the Slack webhook URL with `body: {"text": "{{ inputs.diagnose.content }}"}`. See example 03 for the exact header/body pattern.
- **PagerDuty / Opsgenie** — same shape, different credential and URL.
- **macOS desktop notifications** — a `shell.exec` with `osascript -e 'display notification "{{ inputs.diagnose.content }}"'`. Note that AppleScript doesn't run inside the Docker sandbox; use this from a host-side watcher on the WebSocket event stream instead.

**Still open:** gating alerts on "only when something is unhealthy" needs conditional branching (planned as an `if` node with branch-labeled edges). Today every tick runs the full chain and you filter downstream.
