# Fortress Flow — Example Library

A curated collection of workflows showing Fortress Flow's primitives in real scenarios. Each example is:

- A JSON workflow (`workflow.json`) you can import via **Save** in the UI or `POST /api/workflows`.
- Paired with a `README.md` covering the use case, setup steps, and expected output.
- Where useful, accompanied by a `sample-input.json` for the Run-Input textarea.

## The 13 launch workflows

| # | Name | Trigger | Audience | Directory |
|---|---|---|---|---|
| 01 | Daily Hacker News digest | cron | Everyone | `01-daily-hn-digest/` |
| 02 | PDF auto-classifier | filewatch | Office SMB | `02-pdf-auto-classifier/` |
| 03 | AI code reviewer for GitHub PRs | webhook (HMAC) | Dev | `03-github-ai-reviewer/` |
| 04 | Health monitor with AI diagnosis | cron | Ops / SRE | `04-health-monitor/` |
| 05 | Meeting recording → transcript → summary | filewatch | Knowledge worker | `05-meeting-summary/` |
| 06 | Log anomaly detector with if-node gate | filewatch | Ops / Security | `06-log-anomaly/` |
| 07 | Mollie / Stripe payment processor | webhook (HMAC) | E-commerce | `07-payment-processor/` |
| 08 | Invoice OCR → accounting system | filewatch | SMB | `08-invoice-ocr/` |
| 09a | Local RAG — ingestion | filewatch | Knowledge | `09a-rag-ingestion/` |
| 09b | Local RAG — query (chat with your docs) | manual / webhook | Knowledge | `09b-rag-query/` |
| 10 | Security alert enricher | webhook | SecOps | `10-security-alert-enricher/` |
| 11 | n8n importer — migrate existing n8n workflows via LLM conversion | manual | n8n migrants | `11-n8n-importer/` |
| 12 | Mail triage — IMAP-poll + LLM classify + if-gated alert | mail | Everyone | `12-mail-triage/` |
| **13** | **Daily mail digest** — cron + imap.fetch + LLM summary + HTML report | cron | Everyone | `13-daily-mail-digest/` |

## Loading an example

1. Paste the contents of `workflow.json` into the JSON editor (or `POST /api/workflows`), then **Save**.
2. If the example ships a `sample-input.json`, copy it into the *Run input (JSON)* field.
3. Create any credentials the workflow references via the **Credentials** panel.
4. Hit **Run** — the graph view lights up live.

## Your own workflows

The **Chat planner** writes workflows for you from a one-sentence description. The examples here are hand-crafted reference implementations; for your own scenarios, the planner is the primary tool.

## Input templating

Any string field on `http.request` (url, headers, body-string), `shell.exec` (command, description) and `log` (message) is a MiniJinja template rendered against the merged upstream input. This is what lets a webhook-driven workflow post back to the right PR, or an OCR shell step write to a dated filename.

Quick syntax:

| Pattern | Resolves to |
|---|---|
| `{{ inputs.<pred_id>.<field> }}` | Any predecessor's output field |
| `{{ inputs.webhook.body.pull_request.number }}` | A field inside a JSON webhook payload |
| `{{ inputs.watch.path \| upper }}` | MiniJinja filters work as expected |
| `{{ missing }}` | **Error** — undefined variables fail loudly (no silent empty string) |

The `template` node is still the right tool when you want to build a longer string (receipt body, LLM prompt) and pass the result downstream as its own output. Inline templating is for the short string that belongs *in* the node's config.

