//! `search_chunks` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::TagMatch;

pub const NAME: &str = "search_chunks";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchChunks {
    pub query: String,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match", default)]
    pub match_mode: Option<TagMatch>,
}

impl crate::Method for SearchChunks {
    const NAME: &'static str = NAME;
    type Output = SearchChunksOutput;
}

/// One passage of a document.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChunkHit {
    pub document_id: String,
    pub path: String,
    pub heading_path: Vec<String>,
    pub content: String,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchChunksOutput {
    pub query: String,
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match")]
    pub match_mode: String,
    pub hits: Vec<ChunkHit>,
}
