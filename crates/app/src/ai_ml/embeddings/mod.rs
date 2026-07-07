//! The embeddings surface: shared error/result types and the provider
//! clients underneath (`providers/…`). Single provider today, so callers use
//! [`VoyageContextClient`] directly — when a second provider lands, the
//! model→provider registry + dispatching client live at this level (see the
//! TS embeddings module this mirrors).

pub mod providers;

pub use providers::voyage::VoyageContextClient;

#[derive(Debug, thiserror::Error)]
pub enum EmbedSetupError {
    #[error("reqwest client build failed: {0}")]
    BuildClient(#[from] reqwest::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("embeddings api error ({status}): {body}")]
    Api { status: u16, body: String },
    #[error("embeddings api returned unexpected shape: {0}")]
    Shape(String),
}
