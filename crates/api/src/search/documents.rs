//! `search_documents` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "search_documents";

/// Marker type binding `NAME` to its typed input/output — the server
/// implements `Procedure` on this, clients call through it.
pub struct SearchDocuments;

impl crate::Method for SearchDocuments {
    const NAME: &'static str = NAME;
    type Input = SearchInput;
    type Output = SearchOutput;
}

/// How tag filters combine.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagMatch {
    All,
    Any,
}

impl TagMatch {
    pub fn as_str(self) -> &'static str {
        match self {
            TagMatch::All => "all",
            TagMatch::Any => "any",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchInput {
    pub query: String,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match", default)]
    pub match_mode: Option<TagMatch>,
}

/// One semantic-search hit.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchHitOut {
    pub fs_node_id: String,
    pub path: String,
    pub heading_path: Vec<String>,
    pub content: String,
    pub score: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchOutput {
    pub query: String,
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match")]
    pub match_mode: String,
    pub hits: Vec<SearchHitOut>,
}
