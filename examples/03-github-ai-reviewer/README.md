# 03 — GitHub AI Reviewer

GitHub sends a webhook on pull-request events. Fortress Flow verifies the HMAC signature, fetches the changed files, feeds them to a local LLM for a senior-engineer-style review, and posts the review back as a PR comment — all without the code or the diff ever leaving your machine except for the final comment POST.

## Flow

```
trigger.webhook (HMAC-SHA256 verified)
     ↓
http.request → GitHub API (fetch PR files)
     ↓
llm.call → senior-engineer review prompt
     ↓
http.request → POST comment back to the PR
```

The `pr_webhook` node also feeds directly into `post_comment` (second edge) so the comment URL can template against the original webhook payload.

## How templating is used

- `fetch_diff.url` — `https://api.github.com/repos/{{ inputs.pr_webhook.body.repository.full_name }}/pulls/{{ inputs.pr_webhook.body.pull_request.number }}/files`
- `post_comment.url` — same pattern, against `/issues/{{ … }}/comments`
- `post_comment.body.body` — `"🤖 …\n\n{{ inputs.review.content }}"` — MiniJinja renders inside JSON body fields too (every string leaf is walked).

## Setup

1. **Credential** — add a GitHub personal access token (repo scope):
   ```bash
   curl -X POST http://127.0.0.1:27489/api/credentials \
     -H 'Content-Type: application/json' \
     -d '{"name":"github","kind":"bearer","data":{"token":"ghp_..."}}'
   ```
2. **Webhook secret** — pick a strong random secret (32+ chars) and replace both placeholders in `workflow.json`:
   - `pr_webhook.config.token` — goes into the URL, routes the request
   - `pr_webhook.config.verify_signature.secret` — the shared secret GitHub uses to sign the payload
3. **Register the webhook in GitHub** — Repo → Settings → Webhooks → Add:
   - Payload URL: `http://your-host:27489/hook/<workflow_id>/<token>`
   - Content type: `application/json`
   - Secret: the shared secret from step 2
   - Events: Pull requests

No URL hand-editing per repo any more — `{{ inputs.pr_webhook.body.repository.full_name }}` picks the right repo automatically.

## Test locally

Simulate a GitHub delivery with a signed request:
```sh
BODY='{"action":"opened","number":42,"pull_request":{"number":42,"title":"Test PR"},"repository":{"full_name":"owner/repo"}}'
SIG=$(printf '%s' "$BODY" | openssl dgst -sha256 -hmac "YOUR_SECRET" | sed 's/^.* //')
curl -X POST http://127.0.0.1:27489/hook/<workflow_id>/<token> \
  -H "X-Hub-Signature-256: sha256=$SIG" -H 'Content-Type: application/json' -d "$BODY"
```

A wrong signature returns 401 immediately — that's the HMAC layer doing its job. If the template references a field the payload is missing (e.g. `repository.full_name`), the node fails loudly with an `ExecutionFailed` — easier to debug than a silently empty URL.

## Cost of running it

- **Local** (Ollama on your box): one LLM call per PR event. The heavier the model, the slower the review — start with `qwen3-coder:30b` and downgrade only if latency matters more than quality.
- **GitHub side**: two API calls per PR event (GET files, POST comment). Well below any GitHub rate limit unless you get 5000 PR events/hour.
