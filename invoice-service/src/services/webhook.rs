use hmac::{Hmac, Mac};
use reqwest::Client;
use sha2::Sha256;
use sqlx::{PgPool, Row};
use std::time::Duration;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

const BACKOFF_SECS: [i64; 5] = [60, 300, 1800, 7200, 28800];

pub async fn enqueue_webhook(
    pool: &PgPool,
    business_id: Uuid,
    event_type: &str,
    payload: serde_json::Value,
) {
    let rows = sqlx::query("SELECT id FROM webhook_endpoints WHERE business_id = $1")
        .bind(business_id)
        .fetch_all(pool)
        .await;

    let rows = match rows {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("failed to fetch webhook endpoints: {}", e);
            return;
        }
    };

    for row in rows {
        let endpoint_id: Uuid = row.get("id");
        if let Err(e) = sqlx::query(
            "INSERT INTO webhook_deliveries (endpoint_id, event_type, payload) VALUES ($1, $2, $3)",
        )
        .bind(endpoint_id)
        .bind(event_type)
        .bind(&payload)
        .execute(pool)
        .await
        {
            tracing::error!("failed to enqueue webhook delivery: {}", e);
        }
    }
}

pub fn start_delivery_worker(pool: PgPool) {
    tokio::spawn(async move {
        let client = Client::new();
        loop {
            deliver_pending(&pool, &client).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });
}

async fn deliver_pending(pool: &PgPool, client: &Client) {
    let rows = sqlx::query(
        "SELECT d.id, d.endpoint_id, d.event_type, d.payload::text AS payload_text, d.attempts
         FROM webhook_deliveries d
         WHERE d.status = 'pending' AND d.next_attempt_at <= NOW()
         LIMIT 50",
    )
    .fetch_all(pool)
    .await;

    let rows = match rows {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("webhook worker fetch error: {}", e);
            return;
        }
    };

    for row in rows {
        let delivery_id: Uuid = row.get("id");
        let endpoint_id: Uuid = row.get("endpoint_id");
        let event_type: String = row.get("event_type");
        let payload_text: String = row.get("payload_text");
        let attempts: i32 = row.get("attempts");

        let ep = sqlx::query("SELECT url, secret FROM webhook_endpoints WHERE id = $1")
            .bind(endpoint_id)
            .fetch_optional(pool)
            .await;

        let ep = match ep {
            Ok(Some(r)) => r,
            _ => continue,
        };

        let url: String = ep.get("url");
        let secret: String = ep.get("secret");

        let payload: serde_json::Value = match serde_json::from_str(&payload_text) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let body = serde_json::json!({ "event": event_type, "data": payload });
        let body_str = body.to_string();
        let signature = sign(&secret, &body_str);

        let send_result = tokio::time::timeout(
            Duration::from_secs(10),
            client
                .post(&url)
                .header("Content-Type", "application/json")
                .header("X-Webhook-Signature", format!("sha256={}", signature))
                .body(body_str)
                .send(),
        )
        .await;

        let success = matches!(send_result, Ok(Ok(ref r)) if r.status().is_success());
        let new_attempts = attempts + 1;

        if success {
            let _ = sqlx::query(
                "UPDATE webhook_deliveries SET status = 'delivered', attempts = $1, updated_at = NOW() WHERE id = $2",
            )
            .bind(new_attempts)
            .bind(delivery_id)
            .execute(pool)
            .await;
        } else if new_attempts >= 5 {
            let _ = sqlx::query(
                "UPDATE webhook_deliveries SET status = 'failed', attempts = $1, updated_at = NOW() WHERE id = $2",
            )
            .bind(new_attempts)
            .bind(delivery_id)
            .execute(pool)
            .await;
        } else {
            let delay = BACKOFF_SECS[new_attempts as usize];
            let _ = sqlx::query(
                "UPDATE webhook_deliveries
                 SET attempts = $1, next_attempt_at = NOW() + make_interval(secs => $2), updated_at = NOW()
                 WHERE id = $3",
            )
            .bind(new_attempts)
            .bind(delay)
            .bind(delivery_id)
            .execute(pool)
            .await;
        }
    }
}

fn sign(secret: &str, body: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC key error");
    mac.update(body.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}
