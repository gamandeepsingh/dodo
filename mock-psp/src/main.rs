use axum::{routing::post, Json, Router};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::sleep;
use uuid::Uuid;

#[derive(Deserialize)]
struct ChargeRequest {
    card_token: String,
    amount_cents: i64,
}

#[derive(Serialize)]
struct ChargeResponse {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    psp_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
}

async fn charge(
    Json(req): Json<ChargeRequest>,
) -> (axum::http::StatusCode, Json<ChargeResponse>) {
    let _ = req.amount_cents;
    match req.card_token.as_str() {
        "tok_success" => {
            sleep(Duration::from_millis(100)).await;
            (
                axum::http::StatusCode::OK,
                Json(ChargeResponse {
                    status: "succeeded",
                    psp_ref: Some(Uuid::new_v4().to_string()),
                    code: None,
                }),
            )
        }
        "tok_insufficient_funds" => {
            sleep(Duration::from_millis(100)).await;
            (
                axum::http::StatusCode::OK,
                Json(ChargeResponse {
                    status: "failed",
                    psp_ref: None,
                    code: Some("insufficient_funds"),
                }),
            )
        }
        "tok_card_declined" => {
            sleep(Duration::from_millis(100)).await;
            (
                axum::http::StatusCode::OK,
                Json(ChargeResponse {
                    status: "failed",
                    psp_ref: None,
                    code: Some("card_declined"),
                }),
            )
        }
        "tok_timeout" => {
            sleep(Duration::from_secs(30)).await;
            (
                axum::http::StatusCode::OK,
                Json(ChargeResponse {
                    status: "succeeded",
                    psp_ref: Some(Uuid::new_v4().to_string()),
                    code: None,
                }),
            )
        }
        "tok_network_error" => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(ChargeResponse {
                status: "error",
                psp_ref: None,
                code: Some("network_error"),
            }),
        ),
        _ => (
            axum::http::StatusCode::BAD_REQUEST,
            Json(ChargeResponse {
                status: "failed",
                psp_ref: None,
                code: Some("unknown_token"),
            }),
        ),
    }
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("mock_psp=info".parse().unwrap()),
        )
        .init();

    let app = Router::new().route("/charge", post(charge));
    let port = std::env::var("PORT").unwrap_or_else(|_| "3001".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("mock-psp listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
