# Design Document — Invoice & Payment Service

## Overview

A minimal billing backend: businesses create invoices for customers, customers pay them via a card token, and the business gets notified of state changes through signed webhooks. The service intentionally avoids scope creep; out-of-scope features are called out below.

---

## Invoice State Machine

```mermaid
stateDiagram-v2
    [*] --> draft : invoice created

    draft --> open : finalize
    draft --> void : void

    open --> paid : pay (success)
    open --> open : pay (failure)
    open --> void : void
    open --> uncollectible : mark-uncollectible

    paid --> [*]
    void --> [*]
    uncollectible --> [*]
```

| Transition | Trigger | From | To |
|---|---|---|---|
| Finalize | `POST /invoices/{id}/finalize` | draft | open |
| Pay success | `POST /invoices/{id}/pay` + PSP success | open | paid |
| Pay failure | `POST /invoices/{id}/pay` + PSP failure | open | open |
| Void | `POST /invoices/{id}/void` | draft or open | void |
| Mark uncollectible | `POST /invoices/{id}/mark-uncollectible` | open | uncollectible |

Terminal states: `paid`, `void`, `uncollectible`. Any transition not in the table above is rejected with HTTP 422.

---

## API Key Authentication

Keys are formatted as `dodo_sk_<64 hex chars>` (32 random bytes, CSPRNG). On creation, the full key is returned once and never stored. Only a SHA-256 hash is stored in the database. A short prefix is stored for display purposes.

Requests authenticate via `Authorization: Bearer <key>`. The middleware hashes the supplied key and performs a constant-time lookup. Keys can be revoked by setting `revoked_at`; revoked keys are rejected.

SHA-256 is used rather than bcrypt/argon2 because API keys are long, high-entropy secrets—brute-force resistance requires computational cost only for low-entropy secrets (passwords). SHA-256 is fast and sufficient here.

---

## Money

All monetary values are stored as `BIGINT` cents (integer minor units) in PostgreSQL and as `i64` in Rust. No `FLOAT` or `DECIMAL` appears anywhere in the money path. The server computes `total_cents = sum(quantity * unit_amount_cents)` from line items and ignores any client-supplied total. Single currency: USD.

---

## Payment Idempotency

The `Idempotency-Key` header is required on `POST /invoices/{id}/pay`. The key is stored in `payment_attempts.idempotency_key` with a `UNIQUE` constraint. On duplicate requests, the existing attempt is returned immediately with no side effects—no second PSP call, no state mutation.

The flow:
1. Check for existing attempt by idempotency key → return early if found.
2. Insert attempt with status `pending`.
3. Call PSP (with timeout).
4. Update attempt and invoice state atomically based on result.

---

## PSP Timeout and Failure Handling

PSP calls are wrapped with `tokio::time::timeout` (default 10 seconds, configurable via `PSP_TIMEOUT_SECS`). This catches `tok_timeout` (which sleeps 30 seconds on the PSP side) well within the timeout window.

| PSP outcome | Invoice state | Attempt status |
|---|---|---|
| succeeded | paid | succeeded |
| failed (card error) | open (unchanged) | failed |
| timeout | open (unchanged) | failed (psp_timeout) |
| network error / 5xx | open (unchanged) | failed |

The invoice is never left in a corrupted state. A failed payment simply keeps the invoice `open`, allowing a retry.

---

## Webhook Delivery

Webhook endpoints are registered per-business. When an invoice event occurs, deliveries are enqueued into `webhook_deliveries` as part of the same request (non-blocking—enqueue is fast, actual HTTP delivery is async).

A background worker (spawned at startup via `tokio::spawn`) polls for pending deliveries every 5 seconds. Each delivery:

1. Fetches the endpoint URL and secret.
2. Builds a JSON payload `{ "event": "...", "data": {...} }`.
3. Signs it with HMAC-SHA256 over the per-endpoint secret.
4. Sends `POST` with `X-Webhook-Signature: sha256=<hex>` header.
5. On success → marks `delivered`.
6. On failure → schedules retry with exponential backoff.

Backoff schedule (seconds): 60, 300, 1800, 7200, 28800. After 5 failed attempts the delivery is marked `failed`.

Receivers verify the signature by computing `HMAC-SHA256(endpoint_secret, raw_body)` and comparing to the header value.

Events emitted: `invoice.created`, `invoice.paid`, `invoice.payment_failed`.

---

## Data Model

```
businesses
  └── api_keys
  └── customers
        └── invoices
              └── line_items
              └── payment_attempts
  └── webhook_endpoints
        └── webhook_deliveries
```

All primary keys are UUIDs (v4). Timestamps are `TIMESTAMPTZ` stored in UTC.

---

## What Was Cut and Why

| Feature | Reason |
|---|---|
| Refunds / partial payments | Requires complex state branches; out of scope. Would need a `refunds` table and `refunded` invoice state. |
| Multi-currency | Adds FX complexity; not in requirements. |
| Subscriptions / recurring billing | Out of scope per spec. |
| Rate limiting | Would add Redis or token-bucket middleware. Worth adding before production; documented here instead. |
| Email notifications | Logged as "would send email"; no SMTP integration needed. |
| OAuth | API keys are sufficient for this scope. |
| Production secrets management | Keys are in `.env`; production would use a secrets manager (Vault, AWS Secrets Manager). |

---

## Future Additions

- **Refunds**: Add a `refunds` table, `refunded` and `partially_refunded` invoice states, and a `POST /invoices/{id}/refund` endpoint.
- **Rate limiting**: Per-API-key sliding window in Redis or a Postgres advisory lock.
- **Webhook retries UI**: Expose delivery status and manual retry endpoint.
- **Idempotency key TTL**: Expire old idempotency keys after 24 hours to prevent unbounded table growth.
