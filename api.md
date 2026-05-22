# API Reference

Base URL: `http://localhost:3000`

All authenticated endpoints require:
```
Authorization: Bearer <api_key>
Content-Type: application/json
```

All error responses follow:
```json
{
  "error": {
    "code": "not_found",
    "message": "not found"
  }
}
```

Error codes: `not_found`, `unauthorized`, `invalid_transition`, `conflict`, `bad_request`, `internal_error`.

---

## Businesses

### POST /businesses

Create a business and receive an API key. The key is returned once and never stored.

**Request**
```json
{ "name": "Acme Corp" }
```

**Response 200**
```json
{
  "business_id": "uuid",
  "api_key": "dodo_sk_...",
  "key_prefix": "dodo_sk_a1"
}
```

---

## Customers

### POST /customers

**Request**
```json
{ "name": "Gamandeep Singh", "email": "gaman@example.com" }
```

**Response 200**
```json
{
  "id": "uuid",
  "business_id": "uuid",
  "name": "Gamandeep Singh",
  "email": "gaman@example.com",
  "created_at": "2026-05-21T10:00:00Z"
}
```

**Errors**: `409 conflict` if email already exists for this business.

---

### GET /customers

Returns all customers for the authenticated business.

**Response 200**
```json
{ "data": [ { ...customer } ] }
```

---

### GET /customers/{id}

**Response 200** — customer object  
**Errors**: `404 not_found`

---

## Invoices

### POST /invoices

Server computes `total_cents` from line items. Client-supplied totals are ignored.

**Request**
```json
{
  "customer_id": "uuid",
  "due_date": "2026-06-30",
  "line_items": [
    { "description": "Consulting", "quantity": 2, "unit_amount_cents": 15000 },
    { "description": "Setup fee",  "quantity": 1, "unit_amount_cents": 5000 }
  ]
}
```

**Response 200**
```json
{
  "id": "uuid",
  "business_id": "uuid",
  "customer_id": "uuid",
  "state": "draft",
  "due_date": "2026-06-30",
  "total_cents": 35000,
  "created_at": "...",
  "updated_at": "...",
  "line_items": [
    { "id": "uuid", "invoice_id": "uuid", "description": "Consulting", "quantity": 2, "unit_amount_cents": 15000, "amount_cents": 30000 },
    { "id": "uuid", "invoice_id": "uuid", "description": "Setup fee",  "quantity": 1, "unit_amount_cents": 5000,  "amount_cents": 5000  }
  ]
}
```

---

### GET /invoices?state={state}

Optional `state` filter: `draft`, `open`, `paid`, `void`, `uncollectible`.

**Response 200**
```json
{ "data": [ { ...invoice } ] }
```

---

### GET /invoices/{id}

**Response 200** — invoice with line_items  
**Errors**: `404 not_found`

---

### POST /invoices/{id}/finalize

Transitions `draft → open`.

**Response 200** — updated invoice  
**Errors**: `404 not_found`, `422 invalid_transition`

---

### POST /invoices/{id}/void

Transitions `draft → void` or `open → void`.

**Response 200** — updated invoice  
**Errors**: `404 not_found`, `422 invalid_transition` (if already paid/void/uncollectible)

---

### POST /invoices/{id}/mark-uncollectible

Transitions `open → uncollectible`.

**Response 200** — updated invoice  
**Errors**: `404 not_found`, `422 invalid_transition`

---

## Payments

### POST /invoices/{id}/pay

Attempt to pay an open invoice. Requires `Idempotency-Key` header. Repeating the same key returns the original result with no side effects.

**Headers**
```
Idempotency-Key: <unique string per attempt>
```

**Request**
```json
{ "card_token": "tok_success" }
```

**Response 200**
```json
{
  "id": "uuid",
  "invoice_id": "uuid",
  "idempotency_key": "pay-abc123",
  "card_token": "tok_success",
  "status": "succeeded",
  "psp_ref": "uuid",
  "failure_code": null,
  "created_at": "...",
  "updated_at": "..."
}
```

`status` values: `pending`, `succeeded`, `failed`  
`failure_code` examples: `insufficient_funds`, `card_declined`, `psp_timeout`, `psp_http_500`

**Errors**: `400 bad_request` (missing Idempotency-Key), `404 not_found`, `422 invalid_transition` (invoice not open)

---

## Webhooks

### POST /webhooks/endpoints

Register a URL to receive webhook events.

**Request**
```json
{ "url": "https://your-server.example.com/hook" }
```

**Response 200**
```json
{
  "id": "uuid",
  "business_id": "uuid",
  "url": "https://your-server.example.com/hook",
  "created_at": "..."
}
```

---

### GET /webhooks/endpoints

**Response 200**
```json
{ "data": [ { ...endpoint } ] }
```

---

## Webhook Payload

Events are delivered as `POST` to the registered URL with:

```
Content-Type: application/json
X-Webhook-Signature: sha256=<hex>
```

```json
{
  "event": "invoice.paid",
  "data": { "invoice_id": "uuid", "payment_attempt_id": "uuid" }
}
```

**Verifying the signature:**  
Compute `HMAC-SHA256(endpoint_secret, raw_request_body)` and compare to the value after `sha256=` in the header. The endpoint secret is generated on registration and must be retrieved from your own storage (it's not returned by the list endpoint for security).

**Events emitted:**
- `invoice.created` — on invoice creation
- `invoice.paid` — on successful payment
- `invoice.payment_failed` — on failed payment attempt

Delivery is retried up to 5 times with exponential backoff (60s, 5m, 30m, 2h, 8h). Deliveries not acknowledged with a 2xx response are retried.
