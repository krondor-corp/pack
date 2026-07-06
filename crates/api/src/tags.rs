//! Tag procedure shapes + shared tag-UI constants.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Fallback tag color (slate) used when none is chosen or a value is invalid.
pub const DEFAULT_COLOR: &str = "#64748b";

/// Preset palette offered by every tag-creation surface (settings page,
/// editor create-modal). One list so the surfaces can't drift.
pub const COLOR_PRESETS: &[&str] = &[
    "#ef4444", // red
    "#f59e0b", // amber
    "#10b981", // emerald
    "#3b82f6", // blue
    "#8b5cf6", // violet
    "#ec4899", // pink
    "#64748b", // slate
    "#14b8a6", // teal
];

/// Strict `#rrggbb` check — the one hex validator for every entry point, so a
/// color accepted by the settings form is accepted by /rpc and vice versa.
pub fn is_hex_color(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// Parse the `?tags=a,b` wire format shared by the tree filter, search page,
/// and the WASM filter island: comma-separated, trimmed, empties dropped.
pub fn parse_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// One tag definition row.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TagSummary {
    pub id: String,
    pub name: String,
    pub color: String,
    pub description: Option<String>,
    pub archived_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// ---------- list_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListTagsInput {
    #[serde(default)]
    pub include_archived: bool,
    #[serde(default)]
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ListTagsOutput {
    pub tags: Vec<TagSummary>,
}

// ---------- set_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetTagsInput {
    pub path: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SetTagsOutput {
    pub path: String,
    pub tags: Vec<String>,
}

// ---------- get_tags ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetTagsInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GetTagsOutput {
    pub path: String,
    /// The node's own (directly-assigned) tags.
    pub tags: Vec<String>,
    /// Own tags plus tags inherited from ancestor folders.
    pub effective_tags: Vec<String>,
}

// ---------- create_tag ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateTagInput {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CreateTagOutput {
    pub name: String,
    pub color: String,
}
