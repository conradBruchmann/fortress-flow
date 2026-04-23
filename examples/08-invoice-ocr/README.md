# 08 — Invoice OCR to Accounting

Drop an invoice PDF into `~/Invoices`. Fortress Flow extracts the text, an LLM parses the usual fields into a strict JSON schema (vendor, invoice number, dates, net / gross / VAT, line items), and — once your accounting-system credentials are wired up — POSTs the result.

Works with the most common German accounting SaaS (DATEV, Lexware, Sage) as well as international tools (Xero, QuickBooks, FreshBooks, Zoho Books). Only the final step's URL + body mapping differs.

## Flow

```
trigger.filewatch (~/Invoices/*.pdf)
     ↓
shell.exec → pdftotext (inside Docker sandbox)
     ↓
llm.call (JSON mode) → {vendor, invoice_number, dates, amounts, line_items}
     ↓
log (stand-in for "POST to accounting system")
```

## Setup

1. Build the pdftotext sandbox (same image used by example #02):
   ```sh
   docker build -t ff-sandbox-pdf - <<'DOCKERFILE'
   FROM alpine:latest
   RUN apk add --no-cache poppler-utils
   DOCKERFILE
   ```
2. `mkdir -p ~/Invoices`.
3. Load `workflow.json`, save, enable.

## The JSON schema

Check `extract_fields.config.system` — it's a locked schema the LLM must fill:
```json
{
  "vendor": "ACME GmbH",
  "invoice_number": "2026-04-0031",
  "invoice_date": "2026-04-19",
  "due_date": "2026-05-19",
  "total_net": 1250.00,
  "total_gross": 1487.50,
  "currency": "EUR",
  "vat_rate": 0.19,
  "line_items": [
    { "description": "Rust Consulting (12h)", "quantity": 12, "unit_price": 150 }
  ]
}
```

JSON mode (`format: "json"`) guarantees the LLM returns valid JSON. If a field isn't in the invoice, it returns `null`.

## Accounting integrations

Add an `http.request` node after `extract_fields`. A few common targets:

| System | Endpoint | Notes |
|---|---|---|
| **DATEV** | `https://datev-api.de/v1/bookings` | OAuth2 — use `api_key` credential |
| **Lexware Office** | `https://api.lexoffice.io/v1/vouchers` | bearer token — simple |
| **Xero** | `https://api.xero.com/api.xro/2.0/Invoices` | OAuth2 |
| **QuickBooks** | `https://sandbox-quickbooks.api.intuit.com/v3/...` | OAuth2 |

Body templating from the extracted fields works directly. Example for Lexware Office:

```json
{
  "id": "post_to_lexware",
  "kind": "http.request",
  "config": {
    "method": "POST",
    "url": "https://api.lexoffice.io/v1/vouchers",
    "credential": "lexware",
    "body": {
      "voucherType": "purchaseinvoice",
      "voucherNumber": "{{ inputs.extract_fields.content.invoice_number }}",
      "voucherDate": "{{ inputs.extract_fields.content.invoice_date }}",
      "totalGrossAmount": "{{ inputs.extract_fields.content.total_gross }}"
    }
  }
}
```

Every string leaf inside `body` is MiniJinja-rendered recursively — numbers flow through as strings unless your target API accepts them that way. Wrap in `| int` / `| float` filters if you need numeric JSON values.

## Accuracy note

Modern LLMs extract standard invoice fields with ~95% accuracy on clean PDFs. Scanned / photographed / handwritten invoices drop to 70–85%. For a production pipeline you'd want:
- A second verification step (second LLM cross-check, or a rule-based sanity check on VAT math)
- A human review UI (a future Fortress Flow node: `approval.structured` — currently only `shell.exec` has approval)
