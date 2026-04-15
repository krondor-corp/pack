use std::net::SocketAddr;

#[derive(Debug)]
pub struct Config {
    pub listen_address: SocketAddr,
    pub database_url: String,
    pub log_level: tracing::Level,
    pub host_name: String,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub service_secret: String,
    pub anthropic_api_key: String,
    pub anthropic_model: String,
    pub voyage_api_key: String,
    pub voyage_embedding_model: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("invalid listen address: {0}")]
    InvalidAddress(#[from] std::net::AddrParseError),
    #[error("missing required env var: {0}")]
    MissingEnv(String),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let listen_address: SocketAddr = std::env::var("LISTEN_ADDRESS")
            .unwrap_or_else(|_| "127.0.0.1:9000".to_string())
            .parse()?;

        let database_url = std::env::var("DATABASE_URL")
            .map_err(|_| ConfigError::MissingEnv("DATABASE_URL".into()))?;

        let log_level = std::env::var("LOG_LEVEL")
            .unwrap_or_else(|_| "info".to_string())
            .parse()
            .unwrap_or(tracing::Level::INFO);

        let host_name =
            std::env::var("HOST_NAME").unwrap_or_else(|_| format!("http://{listen_address}"));

        let google_client_id = std::env::var("GOOGLE_O_AUTH_CLIENT_ID")
            .map_err(|_| ConfigError::MissingEnv("GOOGLE_O_AUTH_CLIENT_ID".into()))?;

        let google_client_secret = std::env::var("GOOGLE_O_AUTH_CLIENT_SECRET")
            .map_err(|_| ConfigError::MissingEnv("GOOGLE_O_AUTH_CLIENT_SECRET".into()))?;

        let anthropic_api_key = std::env::var("ANTHROPIC_API_KEY")
            .map_err(|_| ConfigError::MissingEnv("ANTHROPIC_API_KEY".into()))?;

        let anthropic_model =
            std::env::var("ANTHROPIC_MODEL").unwrap_or_else(|_| "claude-sonnet-4-6".to_string());

        let voyage_api_key = std::env::var("VOYAGE_API_KEY")
            .map_err(|_| ConfigError::MissingEnv("VOYAGE_API_KEY".into()))?;

        let voyage_embedding_model = std::env::var("VOYAGE_EMBEDDING_MODEL")
            .unwrap_or_else(|_| "voyage-context-3".to_string());

        let service_secret = std::env::var("SERVICE_SECRET").unwrap_or_else(|_| {
            use rand::Rng;
            let secret: String = rand::rng()
                .sample_iter(&rand::distr::Alphanumeric)
                .take(64)
                .map(char::from)
                .collect();
            tracing::info!("No SERVICE_SECRET set, generated random secret");
            secret
        });

        Ok(Self {
            listen_address,
            database_url,
            log_level,
            host_name,
            google_client_id,
            google_client_secret,
            service_secret,
            anthropic_api_key,
            anthropic_model,
            voyage_api_key,
            voyage_embedding_model,
        })
    }
}
