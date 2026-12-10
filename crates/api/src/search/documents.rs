//! `search_documents` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::TagMatch;

pub const NAME: &str = "search_documents";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchDocuments {
    pub query: String,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match", default)]
    pub match_mode: Option<TagMatch>,
}

impl crate::Method for SearchDocuments {
    const NAME: &'static str = NAME;
    type Output = SearchDocumentsOutput;
}

/// One document, with its best-matching passage as a snippet.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DocumentHit {
    pub id: String,
    pub path: String,
    pub score: f32,
    /// Where in the document the snippet sits. Empty when the match was on
    /// the path alone.
    pub heading_path: Vec<String>,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchDocumentsOutput {
    pub query: String,
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match")]
    pub match_mode: String,
    pub hits: Vec<DocumentHit>,
}
