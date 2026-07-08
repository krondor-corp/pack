//! pg-fs procedures: list/read/write/edit/delete nodes + tag-based find.

pub mod cat;
pub mod edit;
pub mod find_by_tags;
pub mod lock;
pub mod ls;
pub mod rm;
pub mod stat;
pub mod unlock;
pub mod write;

use pack_api::fs::NodeSummary;

use crate::fs::FsNode;

/// The wire summary for a node — the fs procedures' view of `FsNode`.
impl From<&FsNode> for NodeSummary {
    fn from(n: &FsNode) -> Self {
        NodeSummary {
            path: n.path().as_str().to_string(),
            kind: n.node_type().as_str().to_string(),
            size_bytes: n.content().map(|c| c.len() as u64),
            tags: n.tags().to_vec(),
            updated_at: n.updated_at().to_rfc3339(),
        }
    }
}
