//! `create_document` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::DocumentSummary;

pub const NAME: &str = "create_document";

/// Create a document. A path that is taken is refused.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateDocument {
    pub path: String,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

impl crate::Method for CreateDocument {
    const NAME: &'static str = NAME;
    type Output = DocumentSummary;
}
