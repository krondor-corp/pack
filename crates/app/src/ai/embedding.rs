//! Voyage AI contextualized-embeddings client.
//!
//! rig's Voyage provider wraps the plain `/v1/embeddings` endpoint.
//! `voyage-context-3` requires the `/v1/contextualizedembeddings` endpoint,
//! which takes a batch of sibling chunks together so each chunk's vector is
//! informed by the surrounding document context. We call it directly via
//! reqwest.
//!
//! Reference: https://docs.voyageai.com/reference/contextualized-embeddings-api

use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

const ENDPOINT: &str = "https://api.voyageai.com/v1/contextualizedembeddings";
const EMBEDDING_DIM: usize = 1024;

#[derive(Debug, thiserror::Error)]
pub enum EmbedSetupError {
    #[error("reqwest client build failed: {0}")]
    BuildClient(#[from] reqwest::Error),
}

#[derive(Debug, thiserror::Error)]
pub enum EmbedError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("voyage api error ({status}): {body}")]
    Api { status: u16, body: String },
    #[error("voyage returned unexpected shape: {0}")]
    Shape(String),
}

#[derive(Clone)]
pub struct VoyageContextClient {
    http: Client,
    api_key: String,
    model: String,
}

impl VoyageContextClient {
    pub fn new(api_key: &str, model: &str) -> Result<Self, EmbedSetupError> {
        let http = Client::builder().timeout(Duration::from_secs(60)).build()?;
        Ok(Self {
            http,
            api_key: api_key.to_string(),
            model: model.to_string(),
        })
    }

    /// Embed a batch of sibling chunks as a single document context.
    ///
    /// Returns one vector per input chunk, in input order. Always 1024d.
    pub async fn embed_document(&self, chunks: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if chunks.is_empty() {
            return Ok(Vec::new());
        }

        self.embed_batch(chunks, "document").await
    }

    /// Embed a single search query. Returns a 1024d vector aligned with the
    /// document embedding space (same model, `input_type: "query"`).
    pub async fn embed_query(&self, query: &str) -> Result<Vec<f32>, EmbedError> {
        let vectors = self.embed_batch(&[query.to_string()], "query").await?;
        vectors
            .into_iter()
            .next()
            .ok_or_else(|| EmbedError::Shape("no query embedding returned".to_string()))
    }

    async fn embed_batch(
        &self,
        inputs: &[String],
        input_type: &'static str,
    ) -> Result<Vec<Vec<f32>>, EmbedError> {
        let request = ContextRequest {
            inputs: vec![inputs.to_vec()],
            model: &self.model,
            input_type,
            output_dimension: EMBEDDING_DIM,
        };

        let resp = self
            .http
            .post(ENDPOINT)
            .bearer_auth(&self.api_key)
            .json(&request)
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(EmbedError::Api {
                status: status.as_u16(),
                body,
            });
        }

        let parsed: ContextResponse = resp.json().await?;
        let batch = parsed
            .data
            .into_iter()
            .next()
            .ok_or_else(|| EmbedError::Shape("response contained no batches".to_string()))?;

        let mut embeddings: Vec<(usize, Vec<f32>)> = batch
            .data
            .into_iter()
            .map(|e| (e.index, e.embedding))
            .collect();
        embeddings.sort_by_key(|(i, _)| *i);

        if embeddings.len() != inputs.len() {
            return Err(EmbedError::Shape(format!(
                "expected {} embeddings, got {}",
                inputs.len(),
                embeddings.len()
            )));
        }

        Ok(embeddings.into_iter().map(|(_, v)| v).collect())
    }
}

#[derive(Serialize)]
struct ContextRequest<'a> {
    inputs: Vec<Vec<String>>,
    model: &'a str,
    input_type: &'a str,
    output_dimension: usize,
}

#[derive(Deserialize)]
struct ContextResponse {
    data: Vec<ContextBatch>,
}

#[derive(Deserialize)]
struct ContextBatch {
    data: Vec<ContextEmbedding>,
}

#[derive(Deserialize)]
struct ContextEmbedding {
    index: usize,
    embedding: Vec<f32>,
}
