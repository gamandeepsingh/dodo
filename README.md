# Invoice & Payment Service

A minimal billing backend built with Rust (Axum) and PostgreSQL.

## Running (Docker — recommended)

```bash
docker compose up
```

Starts a local Postgres container, the mock PSP, and the invoice service. Migrations run automatically. No manual steps.

## Running locally against an external database (e.g. Supabase)

Set `DATABASE_URL` in `.env` to your Supabase connection string, then start the mock PSP and service separately:

```bash
# Terminal 1 — mock PSP
cargo run -p mock-psp

# Terminal 2 — invoice service (reads DATABASE_URL from .env)
cargo run -p invoice-service
```

## Running locally (without Docker)

Requires a running PostgreSQL database. Set `DATABASE_URL` in `.env`, then:

```bash
# Install sqlx-cli once
cargo install sqlx-cli --no-default-features --features postgres

# Run migrations against the database in .env
sqlx migrate run

# Start the mock PSP (separate terminal)
cargo run -p mock-psp

# Start the invoice service
cargo run -p invoice-service
```

That's it. The database, mock PSP, and API server all start with health checks and migrations run automatically.

The API is available at `http://localhost:3000`.

---

## Curl Examples

### 1. Create a business and get an API key

```bash
curl -s -X POST http://localhost:3000/businesses \
  -H "Content-Type: application/json" \
  -d '{"name": "Acme Corp"}' | tee /tmp/biz.json
```

Copy the `api_key` value — it's shown once. Export it:

```bash
export API_KEY="dodo_sk_..."
```

### 2. Create a customer

```bash
curl -s -X POST http://localhost:3000/customers \
  -H "Authorization: Bearer $API_KEY" \
  -H "Content-Type: application/json" \
  -d '{"name": "Jane Smith", "email": "jane@example.com"}'
```

Copy the `id` and export it:

```bash
export CUSTOMER_ID="..."
```

### 3. Create an invoice

```bash
curl -s -X POST http://localhost:3000/invoices \
  -H "Authorization: Bearer $API_KEY" \
  -H "Content-Type: application/json" \
  -d "{
    \"customer_id\": \"$CUSTOMER_ID\",
    \"due_date\": \"2026-06-30\",
    \"line_items\": [
      {\"description\": \"Consulting\", \"quantity\": 2, \"unit_amount_cents\": 15000},
      {\"description\": \"Setup fee\", \"quantity\": 1, \"unit_amount_cents\": 5000}
    ]
  }"
```

Copy the invoice `id`:

```bash
export INVOICE_ID="..."
```

### 4. Finalize the invoice (draft → open)

```bash
curl -s -X POST http://localhost:3000/invoices/$INVOICE_ID/finalize \
  -H "Authorization: Bearer $API_KEY"
```

### 5. Pay the invoice — success case

```bash
curl -s -X POST http://localhost:3000/invoices/$INVOICE_ID/pay \
  -H "Authorization: Bearer $API_KEY" \
  -H "Content-Type: application/json" \
  -H "Idempotency-Key: pay-$(uuidgen)" \
  -d '{"card_token": "tok_success"}'
```

The invoice state becomes `paid`.

### 6. Pay the invoice — failure case (create a new invoice first)

```bash
curl -s -X POST http://localhost:3000/invoices/$INVOICE_ID/pay \
  -H "Authorization: Bearer $API_KEY" \
  -H "Content-Type: application/json" \
  -H "Idempotency-Key: pay-$(uuidgen)" \
  -d '{"card_token": "tok_insufficient_funds"}'
```

The attempt status is `failed`, the invoice stays `open`.

---

## Mock PSP Tokens

| Token | Behavior |
|---|---|
| `tok_success` | Succeeds after ~100ms |
| `tok_insufficient_funds` | Fails after ~100ms |
| `tok_card_declined` | Fails after ~100ms |
| `tok_timeout` | Sleeps 30s — the service times out after 10s |
| `tok_network_error` | Returns 500 |

---

## Project Structure

```
invoice-service/   Axum HTTP server
mock-psp/          Standalone mock payment processor
migrations/        PostgreSQL migrations (run automatically)
DESIGN.md          Architecture and decisions
AI_USAGE.md        AI tool disclosure
api.md             Full API reference
```
