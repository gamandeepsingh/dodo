use std::sync::Arc;

use axum::{
    extract::FromRef,
    middleware as axum_middleware,
    routing::{get, post},
    Router,
};
use sqlx::{migrate::Migrator, PgPool};
use tower_http::trace::TraceLayer;

mod auth;
mod config;
mod db;
mod error;
mod handlers;
mod models;
mod services;

pub use config::Config;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
}

impl FromRef<AppState> for PgPool {
    fn from_ref(state: &AppState) -> Self {
        state.pool.clone()
    }
}

impl FromRef<AppState> for Arc<Config> {
    fn from_ref(state: &AppState) -> Self {
        state.config.clone()
    }
}

static MIGRATOR: Migrator = sqlx::migrate!("../migrations");

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("invoice_service=info".parse().unwrap())
                .add_directive("tower_http=debug".parse().unwrap()),
        )
        .init();

    let cfg = Arc::new(Config::from_env());
    let pool = db::connect(&cfg.database_url).await;

    MIGRATOR.run(&pool).await.expect("migration failed");

    services::webhook::start_delivery_worker(pool.clone());

    let state = AppState { pool, config: cfg.clone() };

    let authed = Router::new()
        .route("/customers", post(handlers::customers::create_customer).get(handlers::customers::list_customers))
        .route("/customers/:id", get(handlers::customers::get_customer))
        .route("/invoices", post(handlers::invoices::create_invoice).get(handlers::invoices::list_invoices))
        .route("/invoices/:id", get(handlers::invoices::get_invoice))
        .route("/invoices/:id/finalize", post(handlers::invoices::finalize_invoice))
        .route("/invoices/:id/void", post(handlers::invoices::void_invoice))
        .route("/invoices/:id/mark-uncollectible", post(handlers::invoices::mark_uncollectible))
        .route("/invoices/:id/pay", post(handlers::payments::pay_invoice))
        .route("/webhooks/endpoints", post(handlers::webhooks::register_endpoint).get(handlers::webhooks::list_endpoints))
        .layer(axum_middleware::from_fn_with_state(state.clone(), auth::require_auth))
        .with_state(state.clone());

    let app = Router::new()
        .route("/businesses", post(handlers::businesses::create_business))
        .merge(authed)
        .with_state(state)
        .layer(TraceLayer::new_for_http());

    let addr = format!("0.0.0.0:{}", cfg.port);
    tracing::info!("invoice-service listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
