use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "list_skills";

/// Every skill the caller has: Pack's built-in ones and their own, with
/// whether each is being served.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ListSkills {}

impl crate::Method for ListSkills {
    const NAME: &'static str = NAME;
    type Output = ListSkillsOutput;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillSource {
    /// Shipped with Pack.
    BuiltIn,
    /// A `.skill.md` document in the caller's pack.
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SkillStatus {
    /// Served to the caller's agents.
    Published,
    /// Has what a skill requires, and is not published.
    Draft,
    /// Lacks something a skill requires, so it cannot be served: `problem`
    /// says what.
    Incomplete,
    /// It is switched on, but a built-in skill or an earlier published one
    /// of the caller's already has its name, so it is not served.
    NameTaken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SkillEntry {
    /// The `name` in the skill's frontmatter. Empty when it has none.
    pub name: String,
    /// The `description` in the skill's frontmatter. Empty when it has none.
    pub description: String,
    pub source: SkillSource,
    pub status: SkillStatus,
    /// Whether the skill is switched on (`published: true` in its
    /// frontmatter). It is served only when its status is `published`.
    pub published: bool,
    /// What keeps the skill from being served. `None` when nothing does.
    pub problem: Option<String>,
    /// A user skill's document in their pack. `None` for a built-in.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct ListSkillsOutput {
    /// Built-ins first, then the caller's own by path.
    pub skills: Vec<SkillEntry>,
}
