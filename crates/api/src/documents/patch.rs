//! `patch_document_content` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{ContentChange, DocumentRef};

pub const NAME: &str = "patch_document_content";

/// Find a snippet of a document and replace it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatchDocumentContent {
    pub document: DocumentRef,
    pub find: String,
    pub replace: String,
    /// Text to skip past before looking for `find`, when it appears more
    /// than once.
    #[serde(default)]
    pub jump: Option<String>,
}

impl crate::Method for PatchDocumentContent {
    const NAME: &'static str = NAME;
    type Output = ContentChange;
}
