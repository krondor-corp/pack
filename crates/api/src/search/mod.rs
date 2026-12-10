//! Search wire contracts. Two entry points over the same index:
//! `search_chunks` returns passages, `search_documents` returns documents.

use serde::{Deserialize, Serialize};

pub mod chunks;
pub mod documents;

pub use chunks::{ChunkHit, SearchChunks, SearchChunksOutput};
pub use documents::{DocumentHit, SearchDocuments, SearchDocumentsOutput};

/// How tag filters combine.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TagMatch {
    All,
    Any,
}

impl TagMatch {
    pub fn as_str(self) -> &'static str {
        match self {
            TagMatch::All => "all",
            TagMatch::Any => "any",
        }
    }
}
