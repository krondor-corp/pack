//! pg-fs wire contracts, one file per op. Shared row shapes live here.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod cat;
pub mod edit;
pub mod find_by_tags;
pub mod ls;
pub mod rm;
pub mod stat;
pub mod write;

pub use cat::{FsCat, FsCatInput, FsCatOutput};
pub use edit::{FsEdit, FsEditInput, FsEditOutput};
pub use find_by_tags::{FsFindByTags, FsFindByTagsInput, FsFindByTagsOutput};
pub use ls::{FsLs, FsLsInput, FsLsOutput};
pub use rm::{FsRm, FsRmInput, FsRmOutput};
pub use stat::{FsStat, FsStatInput, FsStatOutput};
pub use write::{FsWrite, FsWriteInput, FsWriteOutput};

/// A directory entry / tag-match row.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NodeSummary {
    pub path: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    pub tags: Vec<String>,
    pub updated_at: String,
}
