//! `ls` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::Entry;

pub const NAME: &str = "ls";

/// Browse a folder: the documents and folders inside it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ls {
    /// The folder to look in. Omit for the root.
    #[serde(default)]
    pub path: Option<String>,
    /// List the whole subtree instead of the direct contents.
    #[serde(default)]
    pub deep: bool,
}

impl crate::Method for Ls {
    const NAME: &'static str = NAME;
    type Output = LsOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct LsOutput {
    pub path: String,
    pub entries: Vec<Entry>,
}
