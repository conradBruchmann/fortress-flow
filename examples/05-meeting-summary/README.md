# 05 — Meeting Recorder → Summary

Drop an audio recording in `~/Recordings`. A Docker-sandboxed Whisper transcribes it, then an LLM stream (live in the UI) produces a 3-bullet summary + action items + open questions.

## Flow

```
trigger.filewatch (~/Recordings/*.m4a)
     ↓
shell.exec → whisper (local, inside Docker)   [5–60s depending on length]
     ↓
llm.stream → summary + action items + questions   [streams tokens live]
     ↓
log
```

## Setup

1. Build a Whisper-enabled sandbox image. Whisper on CPU needs ~4 GB RAM and a couple of Python deps:
   ```sh
   docker build -t ff-sandbox-whisper - <<'DOCKERFILE'
   FROM python:3.11-slim
   RUN apt-get update && apt-get install -y ffmpeg && rm -rf /var/lib/apt/lists/*
   RUN pip install --no-cache-dir openai-whisper
   WORKDIR /tmp
   DOCKERFILE
   ```
2. `mkdir -p ~/Recordings`. Drop your .m4a / .mp3 / .wav there.
3. Load `workflow.json`, save, enable.

## The streaming demo moment

When a recording arrives, the `summarize` node lights up in the graph and starts filling in the log panel **token by token** — this is `llm.stream`'s `node_progress` events being merged into a single growing row. On a Mac M-series with `qwen3-coder:30b`, a 15-minute meeting transcript gets summarized in 20–30 seconds.

## Customize

- **Model size** — Whisper's `--model` flag: `tiny` (fast, noisy), `small` (default here), `medium` (slower, best quality on CPU).
- **Language** — Whisper auto-detects. To force a specific language, add `--language de` to the whisper command.
- **Summary style** — edit `summarize.config.system` to change the output format (e.g. ask for a prose summary instead of bullets).

## How templating connects the nodes

The workflow picks up the exact file that fired the trigger — no `ls -t ~/Recordings` guessing:

- `transcribe.command` uses `{{ inputs.watch_recordings.path }}` and `{{ inputs.watch_recordings.filename | replace('.m4a', '.txt') }}` to feed Whisper the right file and read its output.
- `transcribe.description` interpolates the filename so the approval modal shows what's about to be transcribed.

## Open gap — writing the summary back to disk

The final `log` step keeps the summary in the event stream but doesn't persist it to a file. Adding a `shell.exec` step that writes `{{ inputs.summarize.content }}` to `~/meeting-notes/<date>-<slug>.md` requires a **volume-mount feature for `shell.exec`** (post-launch roadmap). The sandbox today runs without host mounts, so the container can't reach your Mac's home directory. Workaround until then: capture the summary via the WebSocket event stream and persist it in your own sink.
