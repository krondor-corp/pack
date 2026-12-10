//! Voyage AI contextualized-embeddings client.
//!
//! rig's Voyage provider wraps the plain `/v1/embeddings` endpoint.
//! `voyage-context-3` requires the `/v1/contextualizedembeddings` endpoint,
//! which takes a batch of sibling chunks together so each chunk's vector is
//! informed by the surrounding document context. We call it directly via
//! reqwest.
//!
//! One call carries `inputs: [[chunk, …], …]`: each inner list is one context
//! window ("document"). A generation that fits one window goes as one inner
//! list. A longer one is packed into several windows, and those into as many
//! requests as the budget needs.
//!
//! Reference: https://docs.voyageai.com/reference/contextualized-embeddings-api

use std::time::Duration;

use reqwest::Client;
use serde::{Deserialize, Serialize};

use super::super::{EmbedError, EmbedSetupError, Embedder};

const ENDPOINT: &str = "https://api.voyageai.com/v1/contextualizedembeddings";
const EMBEDDING_DIM: usize = 1024;

// Request budgets. Token counts here are an estimate (four bytes a token),
// so the ceilings sit well under the provider's published limits, and a
// request that is refused anyway is sent again in halves (`split`).
const BYTES_PER_TOKEN: usize = 4;
/// Ceiling for one context window (one inner list).
const MAX_DOCUMENT_TOKENS: usize = 16_000;
/// Ceiling across every window in one request.
const MAX_REQUEST_TOKENS: usize = 60_000;

/// Attempts for a rate-limited or transient failure before giving up.
const TRANSIENT_ATTEMPTS: u32 = 3;
const TRANSIENT_BACKOFF: Duration = Duration::from_secs(1);

/// One request's shape: documents, each a list of indexes into the caller's
/// chunk slice.
type Request = Vec<Vec<usize>>;

#[derive(Clone)]
pub struct VoyageContextClient {
    http: Client,
    api_key: String,
    model: String,
}

impl VoyageContextClient {
    pub fn new(api_key: &str, model: &str) -> Result<Self, EmbedSetupError> {
        if api_key.trim().is_empty() {
            return Err(EmbedSetupError::MissingApiKey);
        }
        let http = Client::builder().timeout(Duration::from_secs(60)).build()?;
        Ok(Self {
            http,
            api_key: api_key.to_string(),
            model: model.to_string(),
        })
    }

    /// Send one request, retrying rate limits and transient failures with
    /// backoff. Returns vectors grouped as the request's documents are.
    async fn send(
        &self,
        request: &Request,
        chunks: &[String],
        input_type: &'static str,
    ) -> Result<Vec<Vec<Vec<f32>>>, EmbedError> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            match self.send_once(request, chunks, input_type).await {
                Ok(vectors) => return Ok(vectors),
                Err(e) if e.is_retryable() && attempt < TRANSIENT_ATTEMPTS => {
                    let wait = TRANSIENT_BACKOFF * 2u32.pow(attempt - 1);
                    tracing::warn!(error = %e, attempt, ?wait, "embeddings request failed; retrying");
                    tokio::time::sleep(wait).await;
                }
                Err(e) => return Err(e),
            }
        }
    }

    async fn send_once(
        &self,
        request: &Request,
        chunks: &[String],
        input_type: &'static str,
    ) -> Result<Vec<Vec<Vec<f32>>>, EmbedError> {
        let body = ContextRequest {
            inputs: request
                .iter()
                .map(|doc| doc.iter().map(|&i| chunks[i].as_str()).collect())
                .collect(),
            model: &self.model,
            input_type,
            output_dimension: EMBEDDING_DIM,
        };

        let resp = self
            .http
            .post(ENDPOINT)
            .bearer_auth(&self.api_key)
            .json(&body)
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
        let mut batches = parsed.data;
        if batches.len() != request.len() {
            return Err(EmbedError::Shape(format!(
                "expected {} documents, got {}",
                request.len(),
                batches.len()
            )));
        }
        if batches.iter().all(|b| b.index.is_some()) {
            batches.sort_by_key(|b| b.index);
        }

        let mut out = Vec::with_capacity(batches.len());
        for (batch, doc) in batches.into_iter().zip(request) {
            let mut embeddings = batch.data;
            embeddings.sort_by_key(|e| e.index);
            if embeddings.len() != doc.len() {
                return Err(EmbedError::Shape(format!(
                    "expected {} embeddings, got {}",
                    doc.len(),
                    embeddings.len()
                )));
            }
            out.push(embeddings.into_iter().map(|e| e.embedding).collect());
        }
        Ok(out)
    }
}

#[async_trait::async_trait]
impl Embedder for VoyageContextClient {
    fn model(&self) -> &str {
        &self.model
    }

    /// Embed one document's chunks. Returns one 1024d vector per chunk, in
    /// input order.
    async fn embed_document(&self, chunks: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        if chunks.is_empty() {
            return Ok(Vec::new());
        }

        let sizes: Vec<usize> = chunks.iter().map(|c| estimate_tokens(c)).collect();
        let mut vectors: Vec<Option<Vec<f32>>> = vec![None; chunks.len()];

        // Requests still to send, last first.
        let mut pending = pack_requests(pack_documents(&sizes), &sizes);
        pending.reverse();

        while let Some(request) = pending.pop() {
            match self.send(&request, chunks, "document").await {
                Ok(grouped) => {
                    for (doc, doc_vectors) in request.iter().zip(grouped) {
                        for (&i, vector) in doc.iter().zip(doc_vectors) {
                            vectors[i] = Some(vector);
                        }
                    }
                }
                Err(EmbedError::Api { status, body }) if is_size_rejection(status) => {
                    match split(request) {
                        Some((first, second)) => {
                            tracing::debug!(
                                status,
                                "embeddings request refused; sending in halves"
                            );
                            pending.push(second);
                            pending.push(first);
                        }
                        None => return Err(EmbedError::Rejected { status, body }),
                    }
                }
                Err(e) => return Err(e),
            }
        }

        vectors
            .into_iter()
            .map(|v| v.ok_or_else(|| EmbedError::Shape("a chunk came back with no vector".into())))
            .collect()
    }

    /// Embed a single search query. Returns a 1024d vector aligned with the
    /// document embedding space (same model, `input_type: "query"`).
    async fn embed_query(&self, query: &str) -> Result<Vec<f32>, EmbedError> {
        let chunks = [query.to_string()];
        let grouped = self.send(&vec![vec![0]], &chunks, "query").await?;
        grouped
            .into_iter()
            .next()
            .and_then(|doc| doc.into_iter().next())
            .ok_or_else(|| EmbedError::Shape("no query embedding returned".to_string()))
    }
}

fn estimate_tokens(text: &str) -> usize {
    text.len() / BYTES_PER_TOKEN + 1
}

/// A refusal that a smaller request might not get.
fn is_size_rejection(status: u16) -> bool {
    matches!(status, 400 | 413 | 422)
}

/// Pack consecutive chunks into context windows under the per-document
/// ceiling. A chunk larger than the ceiling gets a window to itself.
fn pack_documents(sizes: &[usize]) -> Vec<Vec<usize>> {
    let mut documents: Vec<Vec<usize>> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_tokens = 0;

    for (i, &size) in sizes.iter().enumerate() {
        if !current.is_empty() && current_tokens + size > MAX_DOCUMENT_TOKENS {
            documents.push(std::mem::take(&mut current));
            current_tokens = 0;
        }
        current.push(i);
        current_tokens += size;
    }
    if !current.is_empty() {
        documents.push(current);
    }
    documents
}

/// Pack context windows into requests under the per-request ceiling.
fn pack_requests(documents: Vec<Vec<usize>>, sizes: &[usize]) -> Vec<Request> {
    let mut requests: Vec<Request> = Vec::new();
    let mut current: Request = Vec::new();
    let mut current_tokens = 0;

    for document in documents {
        let tokens: usize = document.iter().map(|&i| sizes[i]).sum();
        if !current.is_empty() && current_tokens + tokens > MAX_REQUEST_TOKENS {
            requests.push(std::mem::take(&mut current));
            current_tokens = 0;
        }
        current.push(document);
        current_tokens += tokens;
    }
    if !current.is_empty() {
        requests.push(current);
    }
    requests
}

/// Halve a refused request: its documents if it has several, otherwise its
/// one document's chunks (which costs those chunks their shared context and
/// nothing else). `None` when it is a single chunk and cannot get smaller.
fn split(mut request: Request) -> Option<(Request, Request)> {
    if request.len() > 1 {
        let second = request.split_off(request.len() / 2);
        return Some((request, second));
    }
    let mut document = request.pop()?;
    if document.len() < 2 {
        return None;
    }
    let second = document.split_off(document.len() / 2);
    Some((vec![document], vec![second]))
}

#[derive(Serialize)]
struct ContextRequest<'a> {
    inputs: Vec<Vec<&'a str>>,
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
    #[serde(default)]
    index: Option<usize>,
}

#[derive(Deserialize)]
struct ContextEmbedding {
    index: usize,
    embedding: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_generation_is_one_window_in_one_request() {
        let sizes = vec![100, 200, 300];
        let documents = pack_documents(&sizes);
        assert_eq!(documents, vec![vec![0, 1, 2]]);
        assert_eq!(pack_requests(documents, &sizes), vec![vec![vec![0, 1, 2]]]);
    }

    #[test]
    fn windows_break_at_the_document_ceiling() {
        let sizes = vec![MAX_DOCUMENT_TOKENS - 10, 20, 30];
        assert_eq!(pack_documents(&sizes), vec![vec![0], vec![1, 2]]);
    }

    #[test]
    fn oversized_chunk_gets_its_own_window() {
        let sizes = vec![10, MAX_DOCUMENT_TOKENS * 2, 10];
        assert_eq!(pack_documents(&sizes), vec![vec![0], vec![1], vec![2]]);
    }

    #[test]
    fn requests_break_at_the_request_ceiling() {
        let sizes = vec![MAX_DOCUMENT_TOKENS; 5];
        let documents = pack_documents(&sizes);
        assert_eq!(documents.len(), 5);
        let requests = pack_requests(documents, &sizes);
        let per_request = MAX_REQUEST_TOKENS / MAX_DOCUMENT_TOKENS;
        assert_eq!(requests[0].len(), per_request);
        let total: usize = requests.iter().map(Vec::len).sum();
        assert_eq!(total, 5);
    }

    #[test]
    fn split_halves_documents_then_chunks_then_stops() {
        let (a, b) = split(vec![vec![0, 1], vec![2], vec![3]]).expect("splits documents");
        assert_eq!(a, vec![vec![0, 1]]);
        assert_eq!(b, vec![vec![2], vec![3]]);

        let (a, b) = split(vec![vec![0, 1, 2]]).expect("splits chunks");
        assert_eq!(a, vec![vec![0]]);
        assert_eq!(b, vec![vec![1, 2]]);

        assert!(split(vec![vec![7]]).is_none());
    }

    #[test]
    fn empty_api_key_is_refused() {
        assert!(matches!(
            VoyageContextClient::new("  ", "voyage-context-3"),
            Err(EmbedSetupError::MissingApiKey)
        ));
    }
}
