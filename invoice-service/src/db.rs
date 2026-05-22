use sqlx::{
    postgres::{PgConnectOptions, PgSslMode},
    PgPool,
};
use std::str::FromStr;

pub async fn connect(database_url: &str) -> PgPool {
    let opts = PgConnectOptions::from_str(database_url)
        .expect("invalid DATABASE_URL")
        .ssl_mode(PgSslMode::Prefer);

    let opts = force_ipv4(opts).await;

    PgPool::connect_with(opts)
        .await
        .expect("Failed to connect to Postgres")
}

async fn force_ipv4(opts: PgConnectOptions) -> PgConnectOptions {
    use std::net::IpAddr;
    use tokio::net::lookup_host;

    let host = opts.get_host().to_string();
    let port = opts.get_port();

    if let Ok(addrs) = lookup_host(format!("{}:{}", host, port)).await {
        for addr in addrs {
            if let IpAddr::V4(ipv4) = addr.ip() {
                return opts.host(&ipv4.to_string());
            }
        }
    }

    opts
}
