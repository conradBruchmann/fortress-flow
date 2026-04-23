# 10 — Security Alert Enricher

Your monitoring stack (Sentry / Grafana / Prometheus Alertmanager / Falco / Wazuh / …) fires a signed webhook. Fortress Flow verifies the signature, normalizes the payload, and has the LLM produce a triage note that's actually useful at 3am: plain-English description, 2–3 likely root causes, and the first command to run.

Designed for the moment when a tired on-call engineer reads the Slack message — the goal is minutes of recovery time saved per incident.

## Flow

```
trigger.webhook (HMAC-verified)
     ↓
transform → normalize the payload (different tools use different shapes)
     ↓
llm.call → SecOps-style triage note
     ↓
log (stand-in for Slack / PagerDuty notification)
```

## Setup

1. Pick any alert source you already use. Popular ones:
   - **Sentry** — Settings → Integrations → Webhooks. Body is typed.
   - **Grafana Alertmanager** — Contact point type `Webhook`, sends a standardized Prometheus alert envelope.
   - **Falco** — configure `http_output` in `falco.yaml` pointing at the Fortress Flow URL.
2. Replace the two placeholders in `workflow.json` (URL-token + HMAC shared secret).
3. Register the webhook in your alert source. Many senders support HMAC signing; the header name varies — set it in `verify_signature.header`.

## The transform step

Different alert sources use different JSON shapes. `extract_alert` uses `jq` coalescing (`//`) to accept any of:
- Sentry's `{title, level, ...}`
- Alertmanager's `{alerts: [{labels: {severity, service}, annotations: {description}}]}`
- A generic `{title, severity, service, message}`

Add more fallbacks if your source has a weird shape; the LLM will tolerate extra fields in `raw`.

## The triage prompt

`enrich.config.system` is deliberately written for Slack-sized output. Modify it if you want different delivery:
- For a PagerDuty incident description: ask for 3-5 sentences, no commands
- For an auto-generated ticket: ask for structured YAML with title, severity, suggested_assignee, runbook_reference

## Wiring up the Slack / PagerDuty push

Add an `http.request` POST after `enrich` with a templated body. Slack example:

```json
{
  "id": "notify_slack",
  "kind": "http.request",
  "config": {
    "method": "POST",
    "url": "https://hooks.slack.com/services/T.../B.../XXX",
    "headers": { "Content-Type": "application/json" },
    "body": {
      "text": "🚨 *{{ inputs.extract_alert.title }}*\n\n{{ inputs.enrich.content }}"
    }
  }
}
```

PagerDuty: same shape, different URL, and use `credential: "pagerduty"` with an events-API integration key.

## Open gaps

- **Gate on severity ≥ P2** — requires conditional routing (planned as `if` node with branch-labeled edges).
- **Dedupe bursts within a time window** — requires state tracking between runs (future feature).

Until then, use your alert source's upstream grouping / rate limiting.
