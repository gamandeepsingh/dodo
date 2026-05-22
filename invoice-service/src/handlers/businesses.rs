use axum::{extract::State, Json};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::AppError;

#[derive(Deserialize)]
pub struct CreateBusinessRequest {
    pub name: String,
}

#[derive(Serialize)]
pub struct CreateBusinessResponse {
    pub business_id: Uuid,
    pub api_key: String,
    pub key_prefix: String,
}

pub async fn create_business(
    State(pool): State<PgPool>,
    Json(body): Json<CreateBusinessRequest>,
) -> Result<Json<CreateBusinessResponse>, AppError> {
    let mut raw_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw_bytes);
    let raw_key = format!("dodo_sk_{}", hex::encode(raw_bytes));
    let key_hash = hex::encode(Sha256::digest(raw_key.as_bytes()));
    let key_prefix = raw_key[..16].to_string();

    let row = sqlx::query("INSERT INTO businesses (name) VALUES ($1) RETURNING id")
        .bind(&body.name)
        .fetch_one(&pool)
        .await?;
    let business_id: Uuid = row.get("id");

    sqlx::query(
        "INSERT INTO api_keys (business_id, key_hash, key_prefix) VALUES ($1, $2, $3)",
    )
    .bind(business_id)
    .bind(&key_hash)
    .bind(&key_prefix)
    .execute(&pool)
    .await?;

    Ok(Json(CreateBusinessResponse {
        business_id,
        api_key: raw_key,
        key_prefix,
    }))
}
