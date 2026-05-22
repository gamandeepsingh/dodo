use axum::{
    extract::{Request, State},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use sqlx::Row;
use uuid::Uuid;

use crate::{error::AppError, AppState};

#[derive(Clone, Debug)]
pub struct AuthenticatedBusiness {
    pub business_id: Uuid,
}

pub async fn require_auth(
    State(AppState { pool, .. }): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let auth_header = req
        .headers()
        .get("Authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.to_string());

    let raw_key = match auth_header {
        Some(k) => k,
        None => return AppError::Unauthorized.into_response(),
    };

    let hash = hex::encode(Sha256::digest(raw_key.as_bytes()));

    let result = sqlx::query(
        "SELECT business_id FROM api_keys WHERE key_hash = $1 AND revoked_at IS NULL",
    )
    .bind(&hash)
    .fetch_optional(&pool)
    .await;

    match result {
        Ok(Some(row)) => {
            req.extensions_mut().insert(AuthenticatedBusiness {
                business_id: row.get("business_id"),
            });
            next.run(req).await
        }
        Ok(None) => AppError::Unauthorized.into_response(),
        Err(e) => AppError::Db(e).into_response(),
    }
}
