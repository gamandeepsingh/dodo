use std::sync::Arc;

use axum::{
    extract::{Extension, Path, State},
    http::HeaderMap,
    Json,
};
use serde::Deserialize;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    config::Config,
    error::AppError,
    auth::AuthenticatedBusiness,
    models::payment::PaymentAttempt,
    services::{psp, webhook::enqueue_webhook},
};

#[derive(Deserialize)]
pub struct PayInvoiceRequest {
    pub card_token: String,
}

pub async fn pay_invoice(
    State(pool): State<PgPool>,
    State(config): State<Arc<Config>>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(invoice_id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<PayInvoiceRequest>,
) -> Result<Json<PaymentAttempt>, AppError> {
    let idempotency_key = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .ok_or_else(|| AppError::BadRequest("Idempotency-Key header is required".into()))?;

    if let Some(existing) = sqlx::query_as::<_, PaymentAttempt>(
        "SELECT id, invoice_id, idempotency_key, card_token, status, failure_code, psp_ref, created_at, updated_at
         FROM payment_attempts WHERE idempotency_key = $1",
    )
    .bind(&idempotency_key)
    .fetch_optional(&pool)
    .await?
    {
        return Ok(Json(existing));
    }

    let inv_row = sqlx::query(
        "SELECT state, total_cents FROM invoices WHERE id = $1 AND business_id = $2",
    )
    .bind(invoice_id)
    .bind(auth.business_id)
    .fetch_optional(&pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let invoice_state: String = inv_row.get("state");
    let amount_cents: i64 = inv_row.get("total_cents");

    if invoice_state != "open" {
        return Err(AppError::InvalidTransition(format!(
            "invoice must be in 'open' state to pay, currently '{}'",
            invoice_state
        )));
    }

    let attempt = sqlx::query_as::<_, PaymentAttempt>(
        "INSERT INTO payment_attempts (invoice_id, idempotency_key, card_token, status)
         VALUES ($1, $2, $3, 'pending')
         RETURNING id, invoice_id, idempotency_key, card_token, status, failure_code, psp_ref, created_at, updated_at",
    )
    .bind(invoice_id)
    .bind(&idempotency_key)
    .bind(&body.card_token)
    .fetch_one(&pool)
    .await?;

    let psp_result = psp::charge(
        &config.psp_base_url,
        config.psp_timeout_secs,
        &body.card_token,
        amount_cents,
    )
    .await;

    let final_attempt = match psp_result {
        psp::PspResult::Succeeded { psp_ref } => {
            sqlx::query("UPDATE invoices SET state = 'paid', updated_at = NOW() WHERE id = $1")
                .bind(invoice_id)
                .execute(&pool)
                .await?;

            let updated = sqlx::query_as::<_, PaymentAttempt>(
                "UPDATE payment_attempts SET status = 'succeeded', psp_ref = $1, updated_at = NOW()
                 WHERE id = $2
                 RETURNING id, invoice_id, idempotency_key, card_token, status, failure_code, psp_ref, created_at, updated_at",
            )
            .bind(&psp_ref)
            .bind(attempt.id)
            .fetch_one(&pool)
            .await?;

            enqueue_webhook(
                &pool,
                auth.business_id,
                "invoice.paid",
                serde_json::json!({ "invoice_id": invoice_id, "payment_attempt_id": attempt.id }),
            )
            .await;

            updated
        }
        psp::PspResult::Failed { code } => {
            let updated = sqlx::query_as::<_, PaymentAttempt>(
                "UPDATE payment_attempts SET status = 'failed', failure_code = $1, updated_at = NOW()
                 WHERE id = $2
                 RETURNING id, invoice_id, idempotency_key, card_token, status, failure_code, psp_ref, created_at, updated_at",
            )
            .bind(&code)
            .bind(attempt.id)
            .fetch_one(&pool)
            .await?;

            enqueue_webhook(
                &pool,
                auth.business_id,
                "invoice.payment_failed",
                serde_json::json!({ "invoice_id": invoice_id, "failure_code": code }),
            )
            .await;

            updated
        }
        psp::PspResult::Error { reason } => {
            sqlx::query_as::<_, PaymentAttempt>(
                "UPDATE payment_attempts SET status = 'failed', failure_code = $1, updated_at = NOW()
                 WHERE id = $2
                 RETURNING id, invoice_id, idempotency_key, card_token, status, failure_code, psp_ref, created_at, updated_at",
            )
            .bind(&reason)
            .bind(attempt.id)
            .fetch_one(&pool)
            .await?
        }
    };

    Ok(Json(final_attempt))
}
