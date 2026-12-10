//! `copy_document` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{DocumentRef, DocumentSummary};

pub const NAME: &str = "copy_document";

/// Copy a document's content to a new path.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyDocument {
    pub document: DocumentRef,
    pub new_path: String,
}

impl crate::Method for CopyDocument {
    const NAME: &'static str = NAME;
    type Output = DocumentSummary;
}
