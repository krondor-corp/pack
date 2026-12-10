//! The embeddings surface: the [`Embedder`] contract, shared error types, and
//! the provider clients underneath (`providers/…`). Single provider today;
//! callers hold an `Arc<dyn Embedder>` (via [`crate::ai_ml::Ai`]) so the
//! indexer and search can be exercised against a fake.

pub mod providers;

pub use providers::voyage::VoyageContextClient;

/// A contextual embedding model.
///
/// `embed_document` takes one document's chunks, in order, and returns one
/// vector per chunk in the same order. Each vector is computed with the
/// chunk's siblings in view, so a generation is always embedded together.
#[async_trait::async_trait]
pub trait Embedder: Send + Sync {
    /// The model identifier stored beside each vector.
    fn model(&self) -> &str;

    async fn embed_document(&self, chunks: &[String]) -> Result<Vec<Vec<f32>>, EmbedError>;

    /// Embed a search query into the document embedding space.
    async fn embed_query(&self, query: &str) -> Result<Vec<f32>, EmbedError>;
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedSetupError {
    #[error("reqwest client build failed: {0}")]
    BuildClient(#[from] reqwest::Error),
    #[error("embeddings api key is empty")]
    MissingApiKey,
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("embeddings api error ({status}): {body}")]
    Api { status: u16, body: String },
    #[error("embeddings api returned unexpected shape: {0}")]
    Shape(String),
    /// The provider refused an input that cannot be split any further.
    /// Retrying the same text will not help.
    #[error("embeddings api rejected an input that cannot be split ({status}): {body}")]
    Rejected { status: u16, body: String },
}

impl EmbedError {
    /// Whether retrying the same input later could succeed.
    pub fn is_retryable(&self) -> bool {
        match self {
            EmbedError::Http(_) => true,
            EmbedError::Api { status, .. } => *status == 429 || *status >= 500,
            EmbedError::Shape(_) | EmbedError::Rejected { .. } => false,
        }
    }
}
