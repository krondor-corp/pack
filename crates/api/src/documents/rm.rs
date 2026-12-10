//! `rm` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::DocumentRef;

pub const NAME: &str = "rm";

/// Remove a document, or a folder with everything in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rm {
    pub document: DocumentRef,
    #[serde(default)]
    pub recursive: bool,
}

impl crate::Method for Rm {
    const NAME: &'static str = NAME;
    type Output = RmOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RmOutput {
    pub path: String,
    pub removed: bool,
}
