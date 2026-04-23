# 09b — RAG Query (Chat with Your Docs)

Ask a question. Fortress Flow embeds the question, retrieves the top-5 most similar documents from the local vector store, builds a grounded prompt, and streams the answer. Zero data leaves your machine.

Pair with example **09a** (RAG ingestion) to populate the `knowledge` collection first.

## Flow

```
trigger.manual  (question comes in via run-input)
     ↓
llm.embed (nomic-embed-text, prefix "search_query: ")
     ↓
vector.query (collection: "knowledge", top_k: 5)
     ↓
template (MiniJinja) → grounded prompt with context
     ↓
llm.stream (qwen3-coder:30b) → streaming answer
     ↓
log
```

## Setup

1. Run example 09a first — add at least one document to `~/knowledge`.
2. Load this workflow, save.

## Test

In the RunPanel:
1. Paste the contents of `sample-input.json` into the **Run-Input (JSON)** textarea:
   ```json
   { "text": "What is Fortress Flow written in and how does it store data?" }
   ```
2. Click **Run**.

The graph lights up node-by-node. In the `answer` node you'll see the response stream in token by token — grounded in whatever you ingested.

## Exposing via webhook

Replace `trigger.manual` with `trigger.webhook`:
```json
{
  "id": "ask",
  "kind": "trigger.webhook",
  "config": { "token": "REPLACE_WITH_32_CHARS" }
}
```
Then POST `{"text": "your question"}` to `/hook/<workflow_id>/<token>` and the workflow runs asynchronously. Combined with a small frontend, this gives you a private ChatGPT-over-your-docs deployment in minutes.

## Tuning

- **Top-k** — default 5 context chunks. Raise to 10 for larger knowledge bases; lower to 3 if you're seeing hallucinated "blends" of separate docs.
- **Model** — `qwen3-coder:30b` is the default. For simpler QA tasks, a smaller model (7B) is often enough and 3× faster. `llama3.2:3b` is a good starting point on modest hardware.
- **Asymmetric prefixes** — `nomic-embed-text` requires `search_query: ` on queries and `search_document: ` on ingest (see example 09a). Both prefixes are set correctly here out of the box.

## The MiniJinja loop

`build_prompt.config.template` is where the classic RAG-prompt lives:
```jinja
Answer using ONLY the context below...

--- CONTEXT ---
{% for r in inputs.retrieve.results %}
[{{ r.id }}, similarity {{ r.similarity }}]
{{ r.source_text }}

{% endfor %}
--- END CONTEXT ---
```

Edit this template to change how the LLM grounds its answer — for example, add instructions to cite source IDs, or to refuse if similarity scores are all below 0.6.
