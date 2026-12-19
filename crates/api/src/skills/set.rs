use serde::{Deserialize, Serialize};

use super::SkillEntry;

pub const NAME: &str = "set_skill";

/// Set what a skill's frontmatter holds: its name, its description, whether
/// it is published. A field left out is left alone, and a document with no
/// frontmatter gets one.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SetSkill {
    /// The skill's `.skill.md` document.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<bool>,
}

impl crate::Method for SetSkill {
    const NAME: &'static str = NAME;
    type Output = SkillEntry;
}
