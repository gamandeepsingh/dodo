use axum::{
    extract::{Extension, Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{auth::AuthenticatedBusiness, error::AppError, models::customer::Customer};

#[derive(Deserialize)]
pub struct CreateCustomerRequest {
    pub name: String,
    pub email: String,
}

#[derive(Serialize)]
pub struct CustomerList {
    pub data: Vec<Customer>,
}

pub async fn create_customer(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Json(body): Json<CreateCustomerRequest>,
) -> Result<Json<Customer>, AppError> {
    let customer = sqlx::query_as::<_, Customer>(
        "INSERT INTO customers (business_id, name, email)
         VALUES ($1, $2, $3)
         RETURNING id, business_id, name, email, created_at",
    )
    .bind(auth.business_id)
    .bind(&body.name)
    .bind(&body.email)
    .fetch_one(&pool)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(ref db) = e {
            if db.constraint() == Some("customers_business_id_email_key") {
                return AppError::Conflict("customer with this email already exists".into());
            }
        }
        AppError::Db(e)
    })?;

    Ok(Json(customer))
}

pub async fn get_customer(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Path(id): Path<Uuid>,
) -> Result<Json<Customer>, AppError> {
    let customer = sqlx::query_as::<_, Customer>(
        "SELECT id, business_id, name, email, created_at
         FROM customers
         WHERE id = $1 AND business_id = $2",
    )
    .bind(id)
    .bind(auth.business_id)
    .fetch_optional(&pool)
    .await?
    .ok_or(AppError::NotFound)?;

    Ok(Json(customer))
}

pub async fn list_customers(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
) -> Result<Json<CustomerList>, AppError> {
    let data = sqlx::query_as::<_, Customer>(
        "SELECT id, business_id, name, email, created_at
         FROM customers
         WHERE business_id = $1
         ORDER BY created_at DESC",
    )
    .bind(auth.business_id)
    .fetch_all(&pool)
    .await?;

    Ok(Json(CustomerList { data }))
}
