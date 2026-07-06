//! pg-fs procedure shapes.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A directory entry / tag-match row.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct NodeSummary {
    pub path: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    pub tags: Vec<String>,
    pub updated_at: String,
}

// ---------- fs_ls ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsLsInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsLsOutput {
    pub path: String,
    pub entries: Vec<NodeSummary>,
}

// ---------- fs_cat ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsCatInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsCatOutput {
    pub path: String,
    pub kind: String,
    pub content: String,
    pub size_bytes: u64,
    pub truncated: bool,
    pub tags: Vec<String>,
    pub updated_at: String,
}

// ---------- fs_stat ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsStatInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsStatOutput {
    pub path: String,
    pub kind: String,
    pub size_bytes: Option<u64>,
    /// Own (directly-assigned) tags.
    pub tags: Vec<String>,
    /// Own tags plus tags inherited from ancestor folders.
    pub effective_tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ---------- fs_find_by_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsFindByTagsInput {
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsFindByTagsOutput {
    pub tags: Vec<String>,
    pub entries: Vec<NodeSummary>,
}

// ---------- fs_write ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsWriteInput {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsWriteOutput {
    pub path: String,
    pub node_id: String,
    pub size_bytes: u64,
    pub tags: Vec<String>,
    pub indexing: String,
}

// ---------- fs_edit ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsEditInput {
    pub path: String,
    pub old_str: String,
    pub new_str: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsEditOutput {
    pub path: String,
    pub node_id: String,
    pub old_size_bytes: u64,
    pub new_size_bytes: u64,
    pub indexing: String,
}

// ---------- fs_rm ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FsRmInput {
    pub path: String,
    #[serde(default)]
    pub recursive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct FsRmOutput {
    pub path: String,
    pub removed: bool,
    pub chunks: String,
}
