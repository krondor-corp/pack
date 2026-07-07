//! AI/ML infrastructure: provider clients (nested per capability —
//! `embeddings/providers/…`) and the shared [`Ai`] handle carried in
//! `AppState`. Subject modules consume these; provider plumbing doesn't live
//! with domain logic.

pub mod embeddings;

pub use embeddings::{EmbedError, EmbedSetupError, VoyageContextClient};

use crate::config::Config;

/// Shared AI handle (embedder) carried in `AppState`.
#[derive(Clone)]
pub struct Ai {
    pub embedder: VoyageContextClient,
}

#[derive(Debug, thiserror::Error)]
pub enum AiSetupError {
    #[error("embedding client init failed: {0}")]
    Embeddings(#[from] EmbedSetupError),
}

impl Ai {
    pub fn from_config(config: &Config) -> Result<Self, AiSetupError> {
        let embedder =
            VoyageContextClient::new(&config.voyage_api_key, &config.voyage_embedding_model)?;
        Ok(Self { embedder })
    }
}
