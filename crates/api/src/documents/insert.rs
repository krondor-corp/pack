//! `insert_document_content` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{ContentChange, DocumentRef};

pub const NAME: &str = "insert_document_content";

/// Insert text into a document without touching the rest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InsertDocumentContent {
    pub document: DocumentRef,
    pub content: String,
    pub position: InsertPosition,
    /// The heading to insert under, outermost first. Required when
    /// `position` is `after_heading`.
    #[serde(default)]
    pub heading: Option<Vec<String>>,
}

impl crate::Method for InsertDocumentContent {
    const NAME: &'static str = NAME;
    type Output = ContentChange;
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsertPosition {
    Start,
    End,
    /// Directly below the heading named by `heading`.
    AfterHeading,
}
