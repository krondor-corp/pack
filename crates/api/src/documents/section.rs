//! `replace_document_section` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{ContentChange, DocumentRef};

pub const NAME: &str = "replace_document_section";

/// Rewrite or delete the section under a heading.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplaceDocumentSection {
    pub document: DocumentRef,
    /// The section's heading, outermost first.
    pub heading: Vec<String>,
    /// The new body under the heading. Omit to delete the heading and
    /// everything under it.
    #[serde(default)]
    pub content: Option<String>,
}

impl crate::Method for ReplaceDocumentSection {
    const NAME: &'static str = NAME;
    type Output = ContentChange;
}
