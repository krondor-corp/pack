//! `replace_document_content` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{ContentChange, DocumentRef};

pub const NAME: &str = "replace_document_content";

/// Replace a document's whole content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaceDocumentContent {
    pub document: DocumentRef,
    pub content: String,
}

impl crate::Method for ReplaceDocumentContent {
    const NAME: &'static str = NAME;
    type Output = ContentChange;
}
