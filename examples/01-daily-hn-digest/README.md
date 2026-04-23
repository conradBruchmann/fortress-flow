# 01 — Daily Hacker News Digest

A five-node workflow that runs every morning at 8:00 local time, fetches the top 10 stories from the Hacker News front page, asks the LLM to cluster them into 3–5 themes, and streams the summary into the run log.

Zero external services beyond Ollama and the public HN/Algolia endpoint.

## Flow

```
trigger.cron (daily 08:00)
     ↓
http.request  → GET hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage=10
     ↓
transform     → .hits | map({title, url, points, author, comments})
     ↓
llm.stream    → clusters the stories into themes, streams tokens live
     ↓
log           → "digest done"
```

During the `llm.stream` step you'll see the summary materialising token-by-token in the event log. On my M-series Mac with `qwen3-coder:30b` that's about 15–30 seconds for ~200 tokens of digest.

## Setup

1. Paste `workflow.json` into the Fortress Flow JSON editor (or import via `POST /api/workflows`) and hit **Speichern**.
2. Make sure the green dot is on (workflow enabled) — the cron schedule will fire automatically at 08:00 server-local time every day.
3. To test right now without waiting for the next tick: click **Run**. The manual trigger fires the same chain.

## Customising

**Change the time** — edit the `trigger.cron` expression. Five-field cron format: `min hour dom month dow`. Examples:
- `0 7 * * *` — every day at 07:00
- `0 */3 * * *` — every 3 hours
- `0 9 * * 1` — every Monday at 09:00

**Change the model** — swap `qwen3-coder:30b` in `summarize.config.model` for any model you have installed. For faster but shorter summaries try `llama3.2:3b`. For highest quality on a Mac, stay with `qwen3-coder:30b`.

**Change the language** — edit `summarize.config.system` and `.prompt`. The prompt is English by default, but the model adapts to whatever language you write in. Add *"Respond in German."* at the end of the prompt, or replace the whole prompt with your language of choice.

**Change the source** — point `fetch_frontpage.config.url` at:
- `https://hn.algolia.com/api/v1/search?tags=story&hitsPerPage=20` — recent stories regardless of front-page status
- `https://hn.algolia.com/api/v1/search_by_date?tags=story&numericFilters=points>100&hitsPerPage=10` — recent stories with >100 points

**Change how many** — `hitsPerPage=10` → `hitsPerPage=25` for a broader sweep. Above ~30 the prompt gets unwieldy; consider two-stage summarisation instead.

## Delivering the digest somewhere useful

The default workflow only logs the result. Add one of these nodes after `summarize` to actually deliver it:

| Delivery | Node | Config |
|---|---|---|
| macOS desktop notification | `shell.exec` | `command: "osascript -e 'display notification \"$(cat)\" with title \"HN Digest\"'"`, `description: "macOS notification"` |
| Linux desktop notification | `shell.exec` | `command: "notify-send 'HN Digest' \"$(cat)\""`, same structure |
| Write to Markdown file | `shell.exec` | `command: "cat >> ~/hn-digest.md"`, with a date header template first |
| Post to Slack | `http.request` | POST to `https://slack.com/api/chat.postMessage`, `credential: "slack"` (requires credential setup) |
| Post to Discord webhook | `http.request` | POST to your Discord webhook URL, body `{content: "..."}` |
| Email | `shell.exec` with `msmtp`/`sendmail`, or `http.request` to Mailgun/SendGrid API with a `mail` credential |

Pipe the LLM output into the delivery node: the `summarize` output is `{content: "...", model: "..."}` — a `transform` with `.inputs.summarize.content` gets you the raw text string, then feed that into a `template` to format, then into your delivery node.

## What the output looks like

A typical run produces something like:

```
Today's Hacker News, 10 stories clustered:

• LLM & AI research (3 stories) — Anthropic released Claude 5 with …
  Top: "Claude 5 is here" — https://anthropic.com/…

• Rust ecosystem (2 stories) — The Rust foundation announced …
  Top: "Rust 1.90 released" — https://blog.rust-lang.org/…

• Security (2 stories) — A zero-day in libcurl …
  Top: "libcurl CVE-2026-…" — https://…

• Hardware (2 stories) — Apple Silicon M5 benchmarks …
  Top: "M5 Ultra benchmarks" — https://…

• Misc (1 story) — …

Mood: AI + Rust dominate, with an unusually calm security week.
```

## Why this example matters for Fortress Flow

Every part of this workflow is a reusable primitive:
- **`trigger.cron` + `http.request` + `transform`** is the universal pattern for pulling data from any API on a schedule.
- **`llm.stream`** shows off token-level streaming in the live graph.
- **`include_input: true`** avoids needing a separate `template` node — the LLM sees the upstream JSON directly.

Swap the API URL and prompt and you have a weekly GitHub-repo-trending digest, a daily arXiv-preprint tracker, a hourly Stock-ticker summary, or whatever else your data source exposes as JSON.
