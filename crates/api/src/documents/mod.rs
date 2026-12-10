//! Document wire contracts, one file per op. Shared shapes live here.
//!
//! Every op that acts on an existing document or folder takes a
//! [`DocumentRef`]: its id or its path. The id survives a rename.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod copy;
pub mod create;
pub mod get;
pub mod insert;
pub mod list;
pub mod ls;
pub mod mkdir;
pub mod mv;
pub mod patch;
pub mod replace;
pub mod rm;
pub mod section;
pub mod update;

pub use copy::CopyDocument;
pub use create::CreateDocument;
pub use get::{GetDocument, GetDocumentOutput};
pub use insert::{InsertDocumentContent, InsertPosition};
pub use list::{ListDocuments, ListDocumentsOutput, SortBy, SortDir};
pub use ls::{Ls, LsOutput};
pub use mkdir::Mkdir;
pub use mv::Mv;
pub use patch::PatchDocumentContent;
pub use replace::ReplaceDocumentContent;
pub use rm::{Rm, RmOutput};
pub use section::ReplaceDocumentSection;
pub use update::{UpdateDocument, UpdateDocumentOutput};

/// How a caller names an existing document or folder.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum DocumentRef {
    Id { id: String },
    Path { path: String },
}

impl DocumentRef {
    pub fn id(id: impl Into<String>) -> Self {
        Self::Id { id: id.into() }
    }

    pub fn path(path: impl Into<String>) -> Self {
        Self::Path { path: path.into() }
    }

    /// Read a command-line argument: a UUID is an id, anything else a path.
    pub fn parse(raw: &str) -> Self {
        let is_uuid = raw.len() == 36
            && raw.char_indices().all(|(i, c)| match i {
                8 | 13 | 18 | 23 => c == '-',
                _ => c.is_ascii_hexdigit(),
            });
        if is_uuid {
            Self::id(raw)
        } else {
            Self::path(raw)
        }
    }
}

/// A document without its content.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DocumentSummary {
    pub id: String,
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    /// The document's own tags (not those inherited from its folders).
    pub tags: Vec<String>,
    pub locked: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// One entry of a folder listing: a document or a folder.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Entry {
    pub id: String,
    pub path: String,
    pub name: String,
    /// `document` or `folder`.
    pub kind: String,
    /// Absent for folders.
    pub size_bytes: Option<u64>,
    pub updated_at: String,
}

/// The result of a content edit.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContentChange {
    pub id: String,
    pub path: String,
    pub old_size_bytes: u64,
    pub new_size_bytes: u64,
    /// `queued`: search picks the change up within about a minute.
    pub indexing: String,
}
