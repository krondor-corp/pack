//! `list_documents` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DocumentSummary;
use crate::search::TagMatch;

pub const NAME: &str = "list_documents";

/// List documents (never folders), one page at a time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListDocuments {
    /// Only documents under this folder, at any depth.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(rename = "match", default)]
    pub match_mode: Option<TagMatch>,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub sort_by: Option<SortBy>,
    #[serde(default)]
    pub sort_dir: Option<SortDir>,
}

impl crate::Method for ListDocuments {
    const NAME: &'static str = NAME;
    type Output = ListDocumentsOutput;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    Path,
    UpdatedAt,
    CreatedAt,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDir {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListDocumentsOutput {
    pub items: Vec<DocumentSummary>,
    /// How many documents match in all, across every page.
    pub total: u64,
    /// Pass as `cursor` for the next page; absent on the last one.
    pub next_cursor: Option<String>,
}
