//! Semantic search: the embedding client and vector search over chunks.

pub mod embedding;
#[allow(clippy::module_inception)]
pub mod search;

use crate::config::Config;

pub use embedding::{EmbedError, VoyageContextClient};
pub use search::{search_documents, SearchError, SearchHit};

/// Shared AI handle (embedder) carried in `AppState`.
#[derive(Clone)]
pub struct Ai {
    pub embedder: VoyageContextClient,
}

#[derive(Debug, thiserror::Error)]
pub enum AiSetupError {
    #[error("voyage client init failed: {0}")]
    Voyage(#[from] embedding::EmbedSetupError),
}

impl Ai {
    pub fn from_config(config: &Config) -> Result<Self, AiSetupError> {
        let embedder =
            VoyageContextClient::new(&config.voyage_api_key, &config.voyage_embedding_model)?;
        Ok(Self { embedder })
    }
}
