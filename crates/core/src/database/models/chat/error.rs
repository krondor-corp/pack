use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum ChatError {
    #[error("thread not found: {0}")]
    ThreadNotFound(Uuid),
    #[error("completion not found: {0}")]
    CompletionNotFound(Uuid),
    #[error("forbidden: {0}")]
    Forbidden(&'static str),
    #[error("invalid state: {0}")]
    InvalidState(String),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("serde: {0}")]
    Serde(#[from] serde_json::Error),
}
