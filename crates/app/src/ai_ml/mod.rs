//! AI/ML infrastructure: provider clients (nested per capability —
//! `embeddings/providers/…`) and the shared [`Ai`] handle carried in
//! `AppState`. Subject modules consume these; provider plumbing doesn't live
//! with domain logic.

pub mod embeddings;

use std::sync::Arc;

pub use embeddings::{EmbedError, EmbedSetupError, Embedder, VoyageContextClient};

use crate::config::Config;

/// Shared AI handle (embedder) carried in `AppState`.
#[derive(Clone)]
pub struct Ai {
    pub embedder: Arc<dyn Embedder>,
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
        Ok(Self::with_embedder(Arc::new(embedder)))
    }

    /// Build the handle around any embedder — the seam tests use.
    pub fn with_embedder(embedder: Arc<dyn Embedder>) -> Self {
        Self { embedder }
    }
}
