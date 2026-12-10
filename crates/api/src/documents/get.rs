//! `get_document` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DocumentRef;

pub const NAME: &str = "get_document";

/// Read one document, with its content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetDocument {
    pub document: DocumentRef,
}

impl crate::Method for GetDocument {
    const NAME: &'static str = NAME;
    type Output = GetDocumentOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct GetDocumentOutput {
    pub id: String,
    pub path: String,
    pub name: String,
    pub content: String,
    pub size_bytes: u64,
    /// True when `content` was cut at the response cap.
    pub truncated: bool,
    pub tags: Vec<String>,
    /// Own tags plus those inherited from the folders above.
    pub effective_tags: Vec<String>,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}
