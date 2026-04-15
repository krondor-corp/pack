pub mod embedding;
pub mod search;

use rig::client::CompletionClient;
use rig::providers::anthropic;

use crate::config::Config;

pub use embedding::{EmbedError, VoyageContextClient};
pub use search::{search_documents, SearchError, SearchHit};

pub type CompletionModel = anthropic::completion::CompletionModel;

#[derive(Clone)]
pub struct Ai {
    pub completion: CompletionModel,
    pub embedder: VoyageContextClient,
}

#[derive(Debug, thiserror::Error)]
pub enum AiSetupError {
    #[error("anthropic client init failed: {0}")]
    Anthropic(rig::http_client::Error),
    #[error("voyage client init failed: {0}")]
    Voyage(#[from] embedding::EmbedSetupError),
}

impl Ai {
    pub fn from_config(config: &Config) -> Result<Self, AiSetupError> {
        // Generous ceiling — Anthropic streaming completions can legitimately
        // run long — but bounded, so a stalled TCP connection can't wedge a
        // worker indefinitely (T-053). rig-core pins its own reqwest 0.13;
        // use the re-export so the type matches its HttpClientExt impl.
        let http = rig::http_client::ReqwestClient::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .map_err(|e| AiSetupError::Anthropic(rig::http_client::Error::Instance(e.into())))?;
        let anthropic_client = anthropic::Client::builder()
            .http_client(http)
            .api_key(&config.anthropic_api_key)
            .build()
            .map_err(AiSetupError::Anthropic)?;
        let completion = anthropic_client.completion_model(&config.anthropic_model);

        let embedder =
            VoyageContextClient::new(&config.voyage_api_key, &config.voyage_embedding_model)?;

        Ok(Self {
            completion,
            embedder,
        })
    }
}
