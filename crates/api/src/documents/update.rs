//! `update_document` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DocumentRef;

pub const NAME: &str = "update_document";

/// Change a document's tags or lock state, or a folder's tags.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateDocument {
    pub document: DocumentRef,
    /// Replaces the current tag set. Omit to leave tags alone.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Lock or unlock the document. Omit to leave it alone.
    #[serde(default)]
    pub locked: Option<bool>,
}

impl crate::Method for UpdateDocument {
    const NAME: &'static str = NAME;
    type Output = UpdateDocumentOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct UpdateDocumentOutput {
    pub id: String,
    pub path: String,
    /// `document` or `folder`.
    pub kind: String,
    pub tags: Vec<String>,
    pub effective_tags: Vec<String>,
    pub locked: bool,
}
