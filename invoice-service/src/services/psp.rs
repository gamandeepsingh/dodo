use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Serialize)]
struct ChargeRequest<'a> {
    card_token: &'a str,
    amount_cents: i64,
}

#[derive(Debug, Deserialize)]
pub struct PspResponse {
    pub status: String,
    pub psp_ref: Option<String>,
    pub code: Option<String>,
}

pub enum PspResult {
    Succeeded { psp_ref: String },
    Failed { code: String },
    Error { reason: String },
}

pub async fn charge(
    psp_base_url: &str,
    timeout_secs: u64,
    card_token: &str,
    amount_cents: i64,
) -> PspResult {
    let client = Client::new();
    let url = format!("{}/charge", psp_base_url);

    let result = tokio::time::timeout(
        Duration::from_secs(timeout_secs),
        client
            .post(&url)
            .json(&ChargeRequest { card_token, amount_cents })
            .send(),
    )
    .await;

    match result {
        Err(_) => PspResult::Error {
            reason: "psp_timeout".to_string(),
        },
        Ok(Err(e)) => PspResult::Error {
            reason: format!("network_error: {}", e),
        },
        Ok(Ok(resp)) => {
            if !resp.status().is_success() {
                return PspResult::Error {
                    reason: format!("psp_http_{}", resp.status().as_u16()),
                };
            }
            match resp.json::<PspResponse>().await {
                Err(e) => PspResult::Error {
                    reason: format!("parse_error: {}", e),
                },
                Ok(psp) => match psp.status.as_str() {
                    "succeeded" => PspResult::Succeeded {
                        psp_ref: psp.psp_ref.unwrap_or_default(),
                    },
                    _ => PspResult::Failed {
                        code: psp.code.unwrap_or_else(|| "unknown".to_string()),
                    },
                },
            }
        }
    }
}
