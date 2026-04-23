# 06 — Log Anomaly Detector

Whenever an application log file is modified, tail the last 100 lines and have the LLM flag anomalies with a severity rating. Useful as a lightweight second pair of eyes on a server you already know well — the LLM doesn't replace your metrics and alerting, it catches the "that's weird" patterns that regex-based alerts miss.

## Flow

```
trigger.filewatch (/var/log/app/*.log)
     ↓
shell.exec → tail -n 100 {{ inputs.watch_log.path }}
     ↓
llm.call → "OK" or "<severity 1-5>: <one-sentence description>"
     ↓
if (inputs.detect.content != 'OK')
     ├── true  → log(level=warn)  ⚠ ANOMALY …
     └── false → log(level=info)  ✓ clean
```

The two branches share the upstream data via unconditional edges (`detect → alert`, `tail_window → quiet_log`) so the log messages can template over `inputs.detect.content` or the raw window size.

## Setup

1. Point `watch_log.config.path` at the directory your app logs to. The default `/var/log/app` assumes a typical Linux layout.
2. Make sure Fortress Flow has read access to that directory.
3. Load, save, enable.

## Why an LLM for this?

Traditional log monitoring catches exact patterns (`grep ERROR`, rate thresholds). An LLM catches *distributions*: "I normally see 100 requests/minute from this user, and now it's 10000". It won't be perfect, but for the cost of one local inference per log rotation, it's a cheap extra safety net.

## Tuning for noise

If the LLM flags too eagerly, tighten the system prompt: add *"Only flag something if you'd wake me up for it at 3am."*

If it misses things, loosen: *"Err on the side of flagging — false positives are cheaper than missed incidents."*

## How templating locks onto the triggering file

`tail_window.command` is `tail -n 100 "{{ inputs.watch_log.path }}"` — always the exact file that changed, no guessing. No more `ls -t | head -1` race conditions when two log files rotate simultaneously.

## Alert-only-on-anomaly — how the gating works

`is_anomaly` evaluates `inputs.detect.content != 'OK'` and outputs `{result: bool}`. The executor then follows the `true` or `false` branch edges accordingly — and under AND-gate semantics, a node with a skipped branch-incoming edge is itself skipped, even if its other incoming edges are active. That means `alert` really only runs on anomalies, never on quiet ticks. No "always fire + filter downstream" workaround.

Swap `quiet_log` for a `shell.exec` that runs your metric-increment, or replace `alert` with an `http.request` POST to Slack / PagerDuty — the gating stays the same.
