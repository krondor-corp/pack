//! Skill procedures: what skills the caller has, and setting what a skill's
//! frontmatter holds. A skill's text is written with the document
//! procedures, as a `.skill.md` document.

pub mod list;
pub mod set;

use pack_api::skills::{SkillEntry, SkillSource, SkillStatus};

use crate::skills::UserSkill;

/// A skill document as the wire gives it.
fn user_entry(skill: &UserSkill) -> SkillEntry {
    let (status, problem) = match &skill.skill {
        Err(lacks) => (SkillStatus::Incomplete, Some(lacks.to_string())),
        Ok(_) if skill.name_taken => (
            SkillStatus::NameTaken,
            Some("another skill has this name".to_string()),
        ),
        Ok(_) if skill.fields.published => (SkillStatus::Published, None),
        Ok(_) => (SkillStatus::Draft, None),
    };
    SkillEntry {
        name: skill.fields.name.clone().unwrap_or_default(),
        description: skill.fields.description.clone().unwrap_or_default(),
        source: SkillSource::User,
        status,
        published: skill.fields.published,
        problem,
        path: Some(skill.path.clone()),
    }
}
