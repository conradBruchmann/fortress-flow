# 02 — PDF Auto Classifier

Drop a PDF into `~/Inbox`. A filesystem trigger fires, a Docker-sandboxed `pdftotext` extracts the text, and an LLM classifies the document into a fixed set of categories (invoice / contract / receipt / manual / report / letter / other).

## Flow

```
trigger.filewatch (~/Inbox/*.pdf)
     ↓
shell.exec → pdftotext (alpine + poppler, inside Docker)
     ↓
llm.call (JSON mode) → { category, reason }
     ↓
log
```

## Setup

1. Make sure your Docker image has `pdftotext`. Alpine doesn't include it by default — build a small image once:
   ```sh
   docker build -t ff-sandbox-pdf - <<'DOCKERFILE'
   FROM alpine:latest
   RUN apk add --no-cache poppler-utils
   DOCKERFILE
   ```
   Then in the workflow set `extract_text.config.image` to `ff-sandbox-pdf`.
2. Create `~/Inbox`: `mkdir -p ~/Inbox`.
3. Load `workflow.json` in Fortress Flow, hit **Save** and enable.

## Test

```sh
cp some-contract.pdf ~/Inbox/
```

Watch the RunPanel: the graph lights up, a few seconds later the log event contains the LLM's classification.

## How templating picks the right PDF

`extract_text.command` is `pdftotext "{{ inputs.watch_inbox.path }}" - | head -c 4000`. The placeholder resolves to the concrete file that fired the trigger — no `ls -t` latest-file heuristic, no race between two PDFs dropped in quick succession.

## Open gap — auto-moving the file into a category folder

Auto-sorting PDFs into `~/Classified/<category>/` requires a second `shell.exec` that runs `mv`. Templating the target path is straightforward — `mv "{{ inputs.watch_inbox.path }}" "~/Classified/{{ inputs.classify.content.category }}/"` — but the sandbox today runs without host-volume mounts, so the container can't see your Mac's `~/Classified`. Volume-mount config for `shell.exec` is on the post-launch roadmap. Workaround until then: route the classification through a process that has access (e.g. a small script on the host that consumes the WebSocket event stream).

## Customize

- **Categories** — edit the `system` prompt of `classify` to change the allowed labels.
- **Languages** — the LLM adapts to whatever language the PDF is in. For consistent output, append *"Respond in English."* to the system prompt.
- **Different source** — replace `trigger.filewatch` with `trigger.cron` if you want to scan a directory on a schedule instead.
