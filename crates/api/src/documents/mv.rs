//! `mv` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::{DocumentRef, Entry};

pub const NAME: &str = "mv";

/// Move or rename a document or folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mv {
    pub document: DocumentRef,
    pub new_path: String,
}

impl crate::Method for Mv {
    const NAME: &'static str = NAME;
    type Output = Entry;
}
