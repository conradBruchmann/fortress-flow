# 07 — Mollie / Stripe Payment Processor

Mollie posts a signed webhook the moment a payment succeeds. Fortress Flow verifies the HMAC, calls Mollie back to fetch the full payment object, extracts the fields we care about, renders a receipt template, and (once sending is wired up) fires off a thank-you email.

Also serves as a template for Stripe / GoCardless / any webhook-based payment processor — the shape is identical, only the URL, signature header, and body format differ.

## Flow

```
trigger.webhook (HMAC-verified)
     ↓
http.request → GET /v2/payments/{id}   (Mollie sends just the id; we pull the full object)
     ↓
transform → pluck {id, amount, currency, method, customer_email, description}
     ↓
template → receipt text (MiniJinja)
     ↓
log (stand-in for "send email")
```

## Setup

1. **Mollie credential**:
   ```bash
   curl -X POST http://127.0.0.1:27489/api/credentials \
     -H 'Content-Type: application/json' \
     -d '{"name":"mollie","kind":"bearer","data":{"token":"live_..."}}'
   ```
2. **Webhook token + shared secret** — replace both placeholders in `workflow.json`. The token is URL-level; the signature secret is what Mollie uses to HMAC the body.
3. **Register the webhook** in Mollie's dashboard: `https://your-host:27489/hook/<workflow_id>/<token>`.

## Stripe variant

Same structure. Swap:
- `mollie_hook.verify_signature.header` → `Stripe-Signature` (Stripe's signature scheme is slightly more involved — version + timestamp; the current generic HMAC check supports only the simplest case. For full Stripe compatibility, post-launch we'll add a dedicated Stripe signer.)
- `fetch_payment.url` → `https://api.stripe.com/v1/payment_intents/{id}`
- `fetch_payment.credential` → `stripe` (register a separate credential).

## How the payment id flows through

`fetch_payment.url` is `https://api.mollie.com/v2/payments/{{ inputs.mollie_hook.body.id }}`. The placeholder resolves at run time against the merged upstream input — `inputs.mollie_hook` is the webhook trigger's output (body, headers, method, fired_at), and `.body.id` picks the payment id Mollie sent.

That's inline templating: short expressions in string-valued config fields. For longer strings (the full receipt body below), use the dedicated `template` node.

> **Mollie form-encoded note.** Mollie historically POSTs `id=tr_xxx` as `application/x-www-form-urlencoded`, not JSON. Our webhook trigger stores the body as a raw string in that case. If your Mollie account is still on the form-encoded webhook, add a `transform` step between `mollie_hook` and `fetch_payment` that parses the body to `{id: ...}`. Newer Mollie integrations and Stripe / GoCardless use JSON bodies, which the template above consumes directly.

## The interesting node here

`receipt` is a proper MiniJinja template — so you can build arbitrarily fancy receipts without any code. Copy-paste the `template` node into other workflows whenever you need to format a string from structured input.
