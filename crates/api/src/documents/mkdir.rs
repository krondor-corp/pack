//! `mkdir` wire contract: method name, input, and output.

use serde::{Deserialize, Serialize};

use super::Entry;

pub const NAME: &str = "mkdir";

/// Create a folder and any missing folders above it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mkdir {
    pub path: String,
}

impl crate::Method for Mkdir {
    const NAME: &'static str = NAME;
    type Output = Entry;
}
