use axum::{
    extract::{Extension, State},
    Json,
};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{auth::AuthenticatedBusiness, error::AppError};

#[derive(Deserialize)]
pub struct RegisterEndpointRequest {
    pub url: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct WebhookEndpoint {
    pub id: Uuid,
    pub business_id: Uuid,
    pub url: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct EndpointList {
    pub data: Vec<WebhookEndpoint>,
}

pub async fn register_endpoint(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
    Json(body): Json<RegisterEndpointRequest>,
) -> Result<Json<WebhookEndpoint>, AppError> {
    let mut raw_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw_bytes);
    let secret = hex::encode(raw_bytes);

    let endpoint = sqlx::query_as::<_, WebhookEndpoint>(
        "INSERT INTO webhook_endpoints (business_id, url, secret)
         VALUES ($1, $2, $3)
         RETURNING id, business_id, url, created_at",
    )
    .bind(auth.business_id)
    .bind(&body.url)
    .bind(&secret)
    .fetch_one(&pool)
    .await?;

    Ok(Json(endpoint))
}

pub async fn list_endpoints(
    State(pool): State<PgPool>,
    Extension(auth): Extension<AuthenticatedBusiness>,
) -> Result<Json<EndpointList>, AppError> {
    let data = sqlx::query_as::<_, WebhookEndpoint>(
        "SELECT id, business_id, url, created_at FROM webhook_endpoints WHERE business_id = $1 ORDER BY created_at DESC",
    )
    .bind(auth.business_id)
    .fetch_all(&pool)
    .await?;

    Ok(Json(EndpointList { data }))
}
