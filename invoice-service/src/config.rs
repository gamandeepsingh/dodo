pub struct Config {
    pub database_url: String,
    pub psp_base_url: String,
    pub psp_timeout_secs: u64,
    pub port: u16,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            database_url: required("DATABASE_URL"),
            psp_base_url: std::env::var("PSP_BASE_URL")
                .unwrap_or_else(|_| "http://mock-psp:3001".to_string()),
            psp_timeout_secs: std::env::var("PSP_TIMEOUT_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10),
            port: std::env::var("PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3000),
        }
    }
}

fn required(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{} must be set", key))
}
