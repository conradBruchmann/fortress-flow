# Fortress Flow — Screencasts via Playwright

Four short recordings that demonstrate the core loops:

| Spec | Duration | What it shows |
|---|---|---|
| `01-planner.spec.ts` | ~30-60 s | Type a sentence → LLM produces a validated DAG → load into editor. |
| `02-gallery.spec.ts` | ~20 s | Open the examples gallery, filter, click a card, workflow lands in the editor. |
| `03-editor.spec.ts` | ~40 s | Drag a node from the palette, connect it, edit config in the side panel. |
| `04-approval.spec.ts` | ~30 s | shell.exec approval flow — modal appears, Run, container runs, finished. |

These are intended as **docs artifacts**, not CI. They record video while exercising a live Fortress Flow instance. The output is then converted to `.mp4` / `.gif` for embedding in the README and example pages.

## Prerequisites

- A running Fortress Flow on `http://127.0.0.1:27489` (set `FF_BASE_URL` to override).
- Ollama running with at least one model (spec 01 talks to the planner).
- Docker running (spec 04 uses the `shell.exec` sandbox).
- Node 20+ and ffmpeg on `$PATH`.

## Setup (one-time)

```sh
cd e2e
npm install
npm run install-browsers   # downloads headed Chromium for Playwright
```

## Record all four

```sh
npm run record
```

Output lands in `output/raw/<spec-name>-chromium/video.webm`.

## Record a single demo

```sh
npm run record:planner
npm run record:gallery
npm run record:editor
npm run record:approval
```

## Convert to distribution formats

```sh
npm run to-mp4    # → output/mp4/<spec>.mp4 (docs / web)
npm run to-gif    # → output/gif/<spec>.gif (README embeds, smaller)
```

Both scripts auto-discover every `.webm` under `output/raw/`.

## Embedding in docs

**In a GitHub README** (MP4 plays inline, GIF as fallback):

```html
<video src="docs/videos/01-planner.mp4" autoplay muted loop playsinline
       poster="docs/videos/01-planner.png">
  <img src="docs/videos/01-planner.gif" alt="Planner demo">
</video>
```

**In an example README** (simpler, GIF only):

```markdown
![Planner demo](../../docs/videos/01-planner.gif)
```

## Caveats

- Welcome overlay is dismissed via `localStorage` in `specs/helpers.ts` so the recordings start from a clean state. If you're testing *that* overlay, skip the helper.
- The planner spec has a 120 s timeout for the LLM call. On `qwen3-coder:30b` it typically returns in 20-60 s; smaller models are faster.
- Selectors lean on the English locale. Most use regex that tolerates English + German; extend if you want to record in another language.
- Video is sized 1280×800 by default. Adjust `viewport` in `playwright.config.ts` for a different aspect.
- These scripts don't run in CI because they require a live backend + Docker + Ollama — see the spec comments for what each one expects.
