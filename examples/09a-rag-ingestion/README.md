# 09a — RAG Ingestion

Drop a markdown file into `~/knowledge`. Fortress Flow reads it, generates an embedding via Ollama's `nomic-embed-text`, and stores the vector + source text in the local SQLite-backed vector store.

Pair with example **09b** (RAG query) to turn your document pile into a chat-over-my-docs assistant that never sends anything to the cloud.

## Flow

```
trigger.filewatch (~/knowledge/*.md)
     ↓
shell.exec → cat <newest-file>
     ↓
llm.embed (nomic-embed-text, prefix "search_document: ")
     ↓
vector.upsert (collection: "knowledge")
     ↓
log
```

## Setup

1. `ollama pull nomic-embed-text` (if you don't have it yet — 137 MB).
2. `mkdir -p ~/knowledge`.
3. Load `workflow.json`, save, enable.

## Test

```sh
cat > ~/knowledge/fortress-flow.md <<'EOF'
Fortress Flow is a local-first workflow automator written in Rust.
It has 17 node types, runs as a single binary, and stores everything in
SQLite. The LLM planner uses Ollama models like qwen3-coder:30b.
EOF
```

In the RunPanel graph you'll see `watch_knowledge → read_file → embed → store → log_ingest` light up in sequence, typically in 1–2 seconds. Run example 09b next and ask "What is Fortress Flow written in?" — the query workflow retrieves this chunk.

## Chunking

This example stores the WHOLE file as a single vector, which works fine for short markdown notes (<1000 tokens). For longer documents you want chunking. Either:
- A second `shell.exec` that splits with `awk` / `csplit` before embedding, or
- Keep this pipeline per-file but enforce small files on disk

True chunking + overlap strategies are a future enhancement. For personal-knowledge-base use, per-file embedding is surprisingly effective.

## The `search_document: ` prefix

`nomic-embed-text` is an **asymmetric** retrieval model: it expects documents to be prefixed with `search_document: ` and queries with `search_query: `. Without the prefixes, retrieval quality drops sharply. The two prefixes tell the model "treat this string as a corpus entry vs. a user question" — despite the name, it's not just a label, it meaningfully changes the embedding.
