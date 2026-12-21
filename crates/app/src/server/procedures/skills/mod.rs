//! Skill procedures: what skills the caller has, and setting what a skill's
//! frontmatter holds. A skill's text is written with the document
//! procedures, as a `.skill.md` document.

pub mod list;
pub mod set;

use pack_api::skills::{SkillEntry, SkillSource};

use crate::skills::{NameHolder, UserSkill};

/// A skill document as the wire gives it.
fn user_entry(skill: &UserSkill) -> SkillEntry {
    let problem = match (&skill.skill, &skill.name_held_by) {
        (Err(lacks), _) => Some(lacks.to_string()),
        (Ok(_), Some(NameHolder::BuiltIn)) => Some("a built-in skill has this name".to_string()),
        (Ok(_), Some(NameHolder::Document(path))) => Some(format!("{path} already has this name")),
        (Ok(_), None) => None,
    };
    SkillEntry {
        name: skill.fields.name.clone().unwrap_or_default(),
        description: skill.fields.description.clone().unwrap_or_default(),
        source: SkillSource::User,
        problem,
        path: Some(skill.path.clone()),
    }
}
