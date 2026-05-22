use axum::{
    extract::{Extension, Path, Query, State},
    Json,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::{
    auth::AuthenticatedBusiness,
    error::AppError,
    models::invoice::{Invoice, InvoiceState, InvoiceWithItems, LineItem},
    services::webhook::enqueue_webhook,
};

#[derive(Deserialize)]
pub struct LineItemInput {
    pub description: String,
    pub quantity: i32,
    pub unit_amount_cents: i64,
}

#[derive(Deserialize)]
pub struct CreateInvoiceRequest {
    pub customer_id: Uuid,
    pub due_date: NaiveDate,
    pub line_items: Vec<LineItemInput>,
}

#[derive(Deserialize)]
pub struct ListInvoicesQuery {
    pub state: Option<String>,
}

#[derive(Serialize)]
pub struct InvoiceList {
    pub data: Vec<Invoice>,
}

pub async fn create_invoice(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Json(body): Json<CreateInvoiceRequest>,
) -> Result<Json<InvoiceWithItems>, AppError> {
    if body.line_items.is_empty() {
        return Err(AppError::BadRequest("line_items cannot be empty".into()));
    }
    for item in &body.line_items {
        if item.quantity <= 0 {
            return Err(AppError::BadRequest("quantity must be positive".into()));
        }
        if item.unit_amount_cents <= 0 {
            return Err(AppError::BadRequest(
                "unit_amount_cents must be positive".into(),
            ));
        }
    }

    let total_cents: i64 = body
        .line_items
        .iter()
        .map(|i| i.quantity as i64 * i.unit_amount_cents)
        .sum();

    let customer_ok = sqlx::query(
        "SELECT id FROM customers WHERE id = $1 AND business_id = $2",
    )
    .bind(body.customer_id)
    .bind(auth.business_id)
    .fetch_optional(&pool)
    .await?;
    if customer_ok.is_none() {
        return Err(AppError::NotFound);
    }

    let mut tx = pool.begin().await?;

    let invoice = sqlx::query_as::<_, Invoice>(
        "INSERT INTO invoices (business_id, customer_id, due_date, total_cents)
         VALUES ($1, $2, $3, $4)
         RETURNING id, business_id, customer_id, state, due_date, total_cents, created_at, updated_at",
    )
    .bind(auth.business_id)
    .bind(body.customer_id)
    .bind(body.due_date)
    .bind(total_cents)
    .fetch_one(&mut *tx)
    .await?;

    let mut line_items: Vec<LineItem> = Vec::new();
    for item in &body.line_items {
        let amount_cents = item.quantity as i64 * item.unit_amount_cents;
        let li = sqlx::query_as::<_, LineItem>(
            "INSERT INTO line_items (invoice_id, description, quantity, unit_amount_cents, amount_cents)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id, invoice_id, description, quantity, unit_amount_cents, amount_cents",
        )
        .bind(invoice.id)
        .bind(&item.description)
        .bind(item.quantity)
        .bind(item.unit_amount_cents)
        .bind(amount_cents)
        .fetch_one(&mut *tx)
        .await?;
        line_items.push(li);
    }

    tx.commit().await?;

    enqueue_webhook(
        &pool,
        auth.business_id,
        "invoice.created",
        serde_json::json!({ "invoice_id": invoice.id, "state": invoice.state }),
    )
    .await;

    Ok(Json(InvoiceWithItems { invoice, line_items }))
}

pub async fn get_invoice(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(id): Path<Uuid>,
) -> Result<Json<InvoiceWithItems>, AppError> {
    let invoice = sqlx::query_as::<_, Invoice>(
        "SELECT id, business_id, customer_id, state, due_date, total_cents, created_at, updated_at
         FROM invoices
         WHERE id = $1 AND business_id = $2",
    )
    .bind(id)
    .bind(auth.business_id)
    .fetch_optional(&pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let line_items = sqlx::query_as::<_, LineItem>(
        "SELECT id, invoice_id, description, quantity, unit_amount_cents, amount_cents
         FROM line_items WHERE invoice_id = $1",
    )
    .bind(id)
    .fetch_all(&pool)
    .await?;

    Ok(Json(InvoiceWithItems { invoice, line_items }))
}

pub async fn list_invoices(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Query(params): Query<ListInvoicesQuery>,
) -> Result<Json<InvoiceList>, AppError> {
    if let Some(ref s) = params.state {
        if InvoiceState::from_str(s).is_none() {
            return Err(AppError::BadRequest(format!("unknown state: {}", s)));
        }
    }

    let data = match params.state {
        Some(state) => sqlx::query_as::<_, Invoice>(
            "SELECT id, business_id, customer_id, state, due_date, total_cents, created_at, updated_at
             FROM invoices WHERE business_id = $1 AND state = $2 ORDER BY created_at DESC",
        )
        .bind(auth.business_id)
        .bind(state)
        .fetch_all(&pool)
        .await?,
        None => sqlx::query_as::<_, Invoice>(
            "SELECT id, business_id, customer_id, state, due_date, total_cents, created_at, updated_at
             FROM invoices WHERE business_id = $1 ORDER BY created_at DESC",
        )
        .bind(auth.business_id)
        .fetch_all(&pool)
        .await?,
    };

    Ok(Json(InvoiceList { data }))
}

pub async fn finalize_invoice(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(id): Path<Uuid>,
) -> Result<Json<Invoice>, AppError> {
    transition_invoice(&pool, id, auth.business_id, "draft", "open").await
}

pub async fn void_invoice(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(id): Path<Uuid>,
) -> Result<Json<Invoice>, AppError> {
    let row = sqlx::query("SELECT state FROM invoices WHERE id = $1 AND business_id = $2")
        .bind(id)
        .bind(auth.business_id)
        .fetch_optional(&pool)
        .await?
        .ok_or(AppError::NotFound)?;

    let current: String = row.get("state");
    match current.as_str() {
        "draft" | "open" => {}
        s => {
            return Err(AppError::InvalidTransition(format!(
                "cannot void invoice in state '{}'",
                s
            )))
        }
    }
    transition_invoice(&pool, id, auth.business_id, &current, "void").await
}

pub async fn mark_uncollectible(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(id): Path<Uuid>,
) -> Result<Json<Invoice>, AppError> {
    transition_invoice(&pool, id, auth.business_id, "open", "uncollectible").await
}

async fn transition_invoice(
    pool: &PgPool,
    id: Uuid,
    business_id: Uuid,
    from: &str,
    to: &str,
) -> Result<Json<Invoice>, AppError> {
    let updated = sqlx::query_as::<_, Invoice>(
        "UPDATE invoices SET state = $1, updated_at = NOW()
         WHERE id = $2 AND business_id = $3 AND state = $4
         RETURNING id, business_id, customer_id, state, due_date, total_cents, created_at, updated_at",
    )
    .bind(to)
    .bind(id)
    .bind(business_id)
    .bind(from)
    .fetch_optional(pool)
    .await?;

    match updated {
        Some(inv) => Ok(Json(inv)),
        None => {
            let exists = sqlx::query(
                "SELECT state FROM invoices WHERE id = $1 AND business_id = $2",
            )
            .bind(id)
            .bind(business_id)
            .fetch_optional(pool)
            .await?;

            match exists {
                None => Err(AppError::NotFound),
                Some(row) => {
                    let state: String = row.get("state");
                    Err(AppError::InvalidTransition(format!(
                        "cannot transition from '{}' to '{}'",
                        state, to
                    )))
                }
            }
        }
    }
}
