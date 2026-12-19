use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::DocumentRef;
use pack_api::skills::{
    is_skill_path, is_valid_name, SkillEntry, EXTENSION, MAX_DESCRIPTION_CHARS,
};

use super::user_entry;
use crate::server::procedures::documents::change_content;
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};
use crate::skills::{with_frontmatter, FrontmatterChange, Skill};

pub use pack_api::skills::set::SetSkill;

#[async_trait]
impl Procedure for SetSkill {
    fn description() -> &'static str {
        "Set what a skill's frontmatter holds: its `name`, its `description`, and whether it \
         is `published` (served to the caller's agents as a prompt). The skill is a document \
         named `*.skill.md`; a field left out is left alone, the document's text is untouched, \
         and a document with no frontmatter gets one. Returns the skill with its new status."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "The skill's document, e.g. `/travel/trip-note.skill.md`." },
                "name": { "type": "string", "description": "Lowercase letters, digits and single hyphens, at most 64 characters." },
                "description": { "type": "string", "description": "What the skill does and when to use it, at most 1024 characters." },
                "published": { "type": "boolean" }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<SkillEntry, ProcedureError> {
        let path = parse_path(&self.path)?;
        if !is_skill_path(path.as_str()) {
            return Err(ProcedureError::InvalidParams(format!(
                "{path} is not a skill: a skill's document is named with {EXTENSION}"
            )));
        }
        if self
            .name
            .as_deref()
            .is_some_and(|n| !is_valid_name(n.trim()))
        {
            return Err(ProcedureError::InvalidParams(
                "name must be lowercase letters, digits and single hyphens, at most 64 characters"
                    .to_string(),
            ));
        }
        if self
            .description
            .as_deref()
            .is_some_and(|d| d.trim().chars().count() > MAX_DESCRIPTION_CHARS)
        {
            return Err(ProcedureError::InvalidParams(format!(
                "description is over {MAX_DESCRIPTION_CHARS} characters"
            )));
        }

        let change = FrontmatterChange {
            name: self.name,
            description: self.description,
            published: self.published,
        };
        let target = DocumentRef::path(path.as_str().to_string());
        change_content(ctx, &target, |current| {
            with_frontmatter(current, &change).map_err(|e| e.to_string())
        })
        .await?;

        Skill::survey(&ctx.state.database, ctx.user.id())
            .await?
            .iter()
            .find(|skill| skill.path == path.as_str())
            .map(user_entry)
            .ok_or_else(|| ProcedureError::Internal(format!("{path} is gone")))
    }
}
