use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::skills::{ListSkillsOutput, SkillEntry, SkillSource};

use super::user_entry;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};
use crate::skills::Skill;

pub use pack_api::skills::list::ListSkills;

#[async_trait]
impl Procedure for ListSkills {
    fn description() -> &'static str {
        "List the caller's skills: Pack's built-in ones, then every document in their pack \
         named `*.skill.md`. Such a document is a skill, served to agents as a prompt (a slash \
         command), once its frontmatter holds a `name` (lowercase letters, digits, hyphens) \
         and a `description`. An entry with no `problem` is being served; otherwise `problem` \
         says what its frontmatter lacks, or which skill already has its name (a built-in, \
         else the oldest document claiming it). To add one, create a document named \
         `<name>.skill.md` in any folder, opening with that frontmatter; to read one, \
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
                problem: None,
                path: None,
            })
            .collect();
        let own = Skill::survey(&ctx.state.database, ctx.user.id()).await?;
        skills.extend(own.iter().map(user_entry));
        Ok(ListSkillsOutput { skills })
    }
}
