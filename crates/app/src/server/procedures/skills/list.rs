use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::skills::{ListSkillsOutput, SkillEntry, SkillSource, SkillStatus};

use super::user_entry;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};
use crate::skills::Skill;

pub use pack_api::skills::list::ListSkills;

#[async_trait]
impl Procedure for ListSkills {
    fn description() -> &'static str {
        "List the caller's skills: Pack's built-in ones, then every document in their pack \
         named `*.skill.md`. A skill is such a document whose frontmatter holds `name` \
         (lowercase letters, digits, hyphens) and `description`; it is served to agents as a \
         prompt (a slash command) once its frontmatter also has `published: true`. Each entry's \
         `status` is `published`, `draft`, `incomplete` (`problem` says what it lacks) or \
         `name_taken`. To add one, create a document named `<name>.skill.md` in any folder; to read one, \
         `get_document` its `path`."
    }

    fn input_schema() -> Value {
        json!({ "type": "object", "properties": {}, "additionalProperties": false })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ListSkillsOutput, ProcedureError> {
        let mut skills: Vec<SkillEntry> = Skill::builtin()
            .iter()
            .map(|skill| SkillEntry {
                name: skill.name().to_string(),
                description: skill.description().to_string(),
                source: SkillSource::BuiltIn,
                status: SkillStatus::Published,
                published: true,
                problem: None,
                path: None,
            })
            .collect();
        let own = Skill::survey(&ctx.state.database, ctx.user.id()).await?;
        skills.extend(own.iter().map(user_entry));
        Ok(ListSkillsOutput { skills })
    }
}
