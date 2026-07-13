//! pg-fs wire contracts, one file per op. Shared row shapes live here.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub mod cat;
pub mod edit;
pub mod find_by_tags;
pub mod lock;
pub mod ls;
pub mod rm;
pub mod stat;
pub mod unlock;
pub mod write;

pub use cat::{FsCat, FsCatOutput};
pub use edit::{FsEdit, FsEditOutput};
pub use find_by_tags::{FsFindByTags, FsFindByTagsOutput};
pub use lock::{FsLock, FsLockOutput};
pub use ls::{FsLs, FsLsOutput};
pub use rm::{FsRm, FsRmOutput};
pub use stat::{FsStat, FsStatOutput};
pub use unlock::{FsUnlock, FsUnlockOutput};
pub use write::{FsWrite, FsWriteOutput};

/// A directory entry / tag-match row.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NodeSummary {
    pub path: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    pub tags: Vec<String>,
    pub updated_at: String,
}
