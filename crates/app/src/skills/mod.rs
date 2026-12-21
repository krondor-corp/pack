//! Skills: guides in the Agent Skills format (agentskills.io) that teach
//! an agent one kind of task.
//!
//! Two sources, one shape:
//!
//!   - **Built-in** skills are Pack's own. They live in the repo's root
//!     `skills/<name>/SKILL.md` (where `npx skills add` looks) and are
//!     compiled into the binary.
//!   - **User** skills are the documents in the user's pack named with the
//!     reserved `.skill.md` extension, wherever they sit. One is served
//!     once its frontmatter holds a `name` and a `description`.
//!
//! Delivery (`server/`) hands them out: both kinds as MCP prompts, which
//! clients show as slash commands, and the built-ins on the public
//! `.well-known` discovery index.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;
use serde_yaml::{Mapping, Value as Yaml};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::Database;
use pack_api::skills::{
    is_skill_path, is_valid_name, split_frontmatter, EXTENSION, MAX_DESCRIPTION_CHARS,
    MAX_NAME_CHARS,
};

use crate::fs::{DocumentSort, FsError, FsNode, ListDocumentsQuery};

/// More skill documents than this are not looked at; a prompt
/// list this long is already unusable as a slash-command menu.
const MAX_USER_SKILLS: i64 = 500;

/// Every built-in skill's file, by folder name. Add a skill by adding its
/// folder under the repo's `skills/` and a line here.
const BUILTIN_FILES: &[(&str, &str)] = &[
    ("pack", include_str!("../../../../skills/pack/SKILL.md")),
    (
        "write-skill",
        include_str!("../../../../skills/write-skill/SKILL.md"),
    ),
];

static BUILTIN: LazyLock<Vec<Skill>> = LazyLock::new(|| {
    BUILTIN_FILES
        .iter()
        .map(|(folder, raw)| {
            // A test parses every built-in, so a bad one fails CI, not boot.
            Skill::parse(raw, SkillSource::BuiltIn)
                .unwrap_or_else(|e| panic!("built-in skill {folder}: {e}"))
        })
        .collect()
});

/// Where a skill comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillSource {
    /// Shipped with Pack.
    BuiltIn,
    /// A document in the user's pack.
    User,
}

/// What a document lacks to be a skill.
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum SkillError {
    #[error("no frontmatter")]
    MissingFrontmatter,
    #[error("unreadable frontmatter: {0}")]
    Frontmatter(String),
    #[error("no name")]
    MissingName,
    #[error("name is not lowercase letters, digits and single hyphens, at most {MAX_NAME_CHARS} characters")]
    InvalidName,
    #[error("no description")]
    MissingDescription,
    #[error("description is over {MAX_DESCRIPTION_CHARS} characters")]
    DescriptionTooLong,
}

/// What a skill's frontmatter may hold. Every field is optional here so a
/// document that lacks one can still be read and shown.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Frontmatter {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

impl Frontmatter {
    /// Read a document's frontmatter. A document with none has none of the
    /// fields.
    pub fn read(raw: &str) -> Result<Self, SkillError> {
        let Some((front, _)) = split_frontmatter(raw) else {
            return Ok(Self::default());
        };
        let parsed: Option<Self> = serde_yaml::from_str(yaml_of(front))
            .map_err(|e| SkillError::Frontmatter(e.to_string()))?;
        Ok(parsed.unwrap_or_default())
    }
}

/// The YAML between a frontmatter block's fences.
fn yaml_of(front: &str) -> &str {
    let after_open = front.split_once('\n').map_or("", |(_, rest)| rest);
    after_open
        .trim_end()
        .strip_suffix("---")
        .unwrap_or(after_open)
}

/// One parsed, valid skill.
#[derive(Debug, Clone)]
pub struct Skill {
    name: String,
    description: String,
    /// The whole file, frontmatter included: what an agent installs as the
    /// skill's `SKILL.md`.
    markdown: String,
    /// Where the instructions start in `markdown`, after the frontmatter.
    body_start: usize,
    source: SkillSource,
}

impl Skill {
    /// Parse a skill's file, holding it to what the Agent Skills format
    /// requires: frontmatter with a kebab-case `name` and a `description`.
    pub fn parse(raw: &str, source: SkillSource) -> Result<Self, SkillError> {
        let (front, _) = split_frontmatter(raw).ok_or(SkillError::MissingFrontmatter)?;
        let fields = Frontmatter::read(raw)?;

        let name = fields.name.unwrap_or_default();
        if name.trim().is_empty() {
            return Err(SkillError::MissingName);
        }
        if !is_valid_name(&name) {
            return Err(SkillError::InvalidName);
        }
        let description = fields.description.unwrap_or_default();
        let description = description.trim();
        if description.is_empty() {
            return Err(SkillError::MissingDescription);
        }
        if description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(SkillError::DescriptionTooLong);
        }

        Ok(Self {
            name,
            description: description.to_string(),
            markdown: raw.to_string(),
            body_start: front.len(),
            source,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn source(&self) -> SkillSource {
        self.source
    }

    /// The whole `SKILL.md`, byte for byte.
    pub fn markdown(&self) -> &str {
        &self.markdown
    }

    /// The instructions alone, without the frontmatter.
    pub fn body(&self) -> &str {
        self.markdown[self.body_start..].trim()
    }

    /// `sha256:` plus the hex SHA-256 of the exact bytes of `markdown`, as
    /// the discovery index gives it.
    pub fn digest(&self) -> String {
        let hash = Sha256::digest(self.markdown.as_bytes());
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        format!("sha256:{hex}")
    }

    /// Pack's own skills, compiled in.
    pub fn builtin() -> &'static [Skill] {
        &BUILTIN
    }

    /// One built-in skill by name.
    pub fn builtin_by_name(name: &str) -> Option<&'static Skill> {
        Self::builtin().iter().find(|s| s.name == name)
    }

    /// Every skill document in the user's pack, by path, with the skill it
    /// parses to or what it lacks.
    ///
    /// A name means one skill: a built-in's, else the oldest document that
    /// claims it, so a new document cannot take the name from a skill that
    /// is being served.
    pub async fn survey(db: &Database, user_id: Uuid) -> Result<Vec<UserSkill>, FsError> {
        let (documents, _) = FsNode::list_documents(
            db,
            user_id,
            &ListDocumentsQuery {
                under: None,
                name_suffix: Some(EXTENSION),
                tags: &[],
                match_all: false,
                sort_by: DocumentSort::CreatedAt,
                descending: false,
                limit: MAX_USER_SKILLS,
                offset: 0,
            },
        )
        .await?;

        // Oldest first, so each name goes to the first document to claim it.
        let mut holders: HashMap<String, NameHolder> = Self::builtin()
            .iter()
            .map(|s| (s.name().to_string(), NameHolder::BuiltIn))
            .collect();
        let mut skills: Vec<UserSkill> = documents
            .iter()
            // The query matches on the extension alone; a document named
            // with nothing before it is not a skill.
            .filter(|doc| is_skill_path(doc.path().as_str()))
            .map(|doc| {
                let raw = doc.content().unwrap_or_default();
                let path = doc.path().as_str().to_string();
                let skill = Skill::parse(raw, SkillSource::User);
                let name_held_by =
                    skill
                        .as_ref()
                        .ok()
                        .and_then(|skill| match holders.get(skill.name()) {
                            Some(holder) => Some(holder.clone()),
                            None => {
                                holders.insert(
                                    skill.name().to_string(),
                                    NameHolder::Document(path.clone()),
                                );
                                None
                            }
                        });
                UserSkill {
                    path,
                    fields: Frontmatter::read(raw).unwrap_or_default(),
                    skill,
                    name_held_by,
                }
            })
            .collect();
        skills.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(skills)
    }

    /// Every skill this user's agents get: the built-ins, then the user's
    /// own.
    pub async fn for_user(db: &Database, user_id: Uuid) -> Result<Vec<Skill>, FsError> {
        let mut skills = Self::builtin().to_vec();
        skills.extend(
            Self::survey(db, user_id)
                .await?
                .into_iter()
                .filter(UserSkill::is_served)
                .filter_map(|entry| entry.skill.ok()),
        );
        Ok(skills)
    }

    /// One of the skills this user's agents get, by name.
    pub async fn find(db: &Database, user_id: Uuid, name: &str) -> Result<Option<Skill>, FsError> {
        if let Some(skill) = Self::builtin_by_name(name) {
            return Ok(Some(skill.clone()));
        }
        if !is_valid_name(name) {
            return Ok(None);
        }
        Ok(Self::for_user(db, user_id)
            .await?
            .into_iter()
            .find(|skill| skill.name() == name))
    }
}

/// One `.skill.md` document in a user's pack.
#[derive(Debug, Clone)]
pub struct UserSkill {
    pub path: String,
    /// What its frontmatter holds, as far as it could be read.
    pub fields: Frontmatter,
    /// The skill it is, or what it lacks to be one.
    pub skill: Result<Skill, SkillError>,
    /// The skill that already has its name, when one does.
    pub name_held_by: Option<NameHolder>,
}

/// What holds a skill name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameHolder {
    /// One of Pack's built-in skills.
    BuiltIn,
    /// An older document in the user's pack, by path.
    Document(String),
}

impl UserSkill {
    /// Do the user's agents get it: complete, and its name its own?
    pub fn is_served(&self) -> bool {
        self.skill.is_ok() && self.name_held_by.is_none()
    }
}

/// What to set in a document's frontmatter. `None` leaves a field as it is.
#[derive(Debug, Clone, Default)]
pub struct FrontmatterChange {
    pub name: Option<String>,
    pub description: Option<String>,
}

/// `raw` with its frontmatter changed. Keys it does not know are kept, and
/// a document with no frontmatter gets one.
pub fn with_frontmatter(raw: &str, change: &FrontmatterChange) -> Result<String, SkillError> {
    let (mut fields, body) = match split_frontmatter(raw) {
        Some((front, body)) => {
            let parsed: Option<Mapping> = serde_yaml::from_str(yaml_of(front))
                .map_err(|e| SkillError::Frontmatter(e.to_string()))?;
            (
                parsed.unwrap_or_default(),
                body.trim_start_matches(['\n', '\r']),
            )
        }
        None => (Mapping::new(), raw),
    };
    if let Some(name) = &change.name {
        fields.insert("name".into(), Yaml::String(name.trim().to_string()));
    }
    if let Some(description) = &change.description {
        fields.insert(
            "description".into(),
            Yaml::String(description.trim().to_string()),
        );
    }
    let yaml =
        serde_yaml::to_string(&fields).map_err(|e| SkillError::Frontmatter(e.to_string()))?;
    Ok(format!("---\n{yaml}---\n\n{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "---\nname: fzf-picker\ndescription: Build a picker. Use when asked for one.\n---\n\n# fzf-picker\n\nDo the thing.\n";

    #[test]
    fn every_builtin_skill_is_valid_and_named_for_its_folder() {
        let mut names = Vec::new();
        for (folder, raw) in BUILTIN_FILES {
            let skill = Skill::parse(raw, SkillSource::BuiltIn)
                .unwrap_or_else(|e| panic!("built-in skill {folder}: {e}"));
            assert_eq!(skill.name(), *folder, "name must match its folder");
            assert!(!skill.body().is_empty(), "{folder} has no instructions");
            names.push(skill.name().to_string());
        }
        let count = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count, "two built-in skills share a name");
        assert_eq!(Skill::builtin().len(), count);
    }

    #[test]
    fn parses_a_skill_file() {
        let skill = Skill::parse(VALID, SkillSource::User).unwrap();
        assert_eq!(skill.name(), "fzf-picker");
        assert_eq!(
            skill.description(),
            "Build a picker. Use when asked for one."
        );
        assert_eq!(skill.markdown(), VALID);
        assert_eq!(skill.body(), "# fzf-picker\n\nDo the thing.");
        assert_eq!(skill.source(), SkillSource::User);
    }

    #[test]
    fn digest_is_over_the_whole_file() {
        let skill = Skill::parse(VALID, SkillSource::User).unwrap();
        let digest = skill.digest();
        assert!(digest.starts_with("sha256:"));
        assert_eq!(digest.len(), "sha256:".len() + 64);
        let other = Skill::parse(&format!("{VALID}more\n"), SkillSource::User).unwrap();
        assert_ne!(digest, other.digest());
    }

    #[test]
    fn says_what_a_document_lacks() {
        let parse = |raw: &str| Skill::parse(raw, SkillSource::User).unwrap_err();

        assert_eq!(parse("# Just a note\n"), SkillError::MissingFrontmatter);
        assert_eq!(
            parse("---\nname: x\ndescription: never closed\n"),
            SkillError::MissingFrontmatter
        );
        assert!(matches!(
            parse("---\nname: [x\n---\nbody\n"),
            SkillError::Frontmatter(_)
        ));
        assert_eq!(parse("---\n---\nbody\n"), SkillError::MissingName);
        assert_eq!(parse("---\ndescription: d\n---\n"), SkillError::MissingName);
        assert_eq!(
            parse("---\nname: Bad_Name\ndescription: d\n---\n"),
            SkillError::InvalidName
        );
        assert_eq!(
            parse("---\nname: x\n---\nbody\n"),
            SkillError::MissingDescription
        );
        assert_eq!(
            parse("---\nname: x\ndescription: \"  \"\n---\n"),
            SkillError::MissingDescription
        );
        let long = format!("---\nname: x\ndescription: {}\n---\n", "d".repeat(1025));
        assert_eq!(parse(&long), SkillError::DescriptionTooLong);
    }

    #[test]
    fn frontmatter_is_changed_in_place() {
        let change = |raw: &str, change: FrontmatterChange| with_frontmatter(raw, &change).unwrap();

        // Changing one field keeps the rest, body included.
        let described = change(
            VALID,
            FrontmatterChange {
                description: Some("Pick things.".into()),
                ..Default::default()
            },
        );
        let skill = Skill::parse(&described, SkillSource::User).unwrap();
        assert_eq!(skill.name(), "fzf-picker");
        assert_eq!(skill.description(), "Pick things.");
        assert_eq!(skill.body(), "# fzf-picker\n\nDo the thing.");

        // A plain document becomes a skill, and a description with YAML in
        // it survives.
        let made = change(
            "# Notes\n\nSome text.\n",
            FrontmatterChange {
                name: Some("notes".into()),
                description: Some("Use when: asked. It's \"quoted\" #too".into()),
            },
        );
        let skill = Skill::parse(&made, SkillSource::User).unwrap();
        assert_eq!(skill.description(), "Use when: asked. It's \"quoted\" #too");
        assert_eq!(skill.body(), "# Notes\n\nSome text.");

        // Keys it does not know stay.
        let extra = change(
            "---\nname: x\nlicense: MIT\n---\nbody\n",
            FrontmatterChange {
                description: Some("d".into()),
                ..Default::default()
            },
        );
        assert!(extra.contains("license: MIT"));
        assert!(Skill::parse(&extra, SkillSource::User).is_ok());

        // Changing it twice does not grow the document.
        let again = change(
            &described,
            FrontmatterChange {
                description: Some("Pick things.".into()),
                ..Default::default()
            },
        );
        assert_eq!(again, described);

        assert!(with_frontmatter("---\nname: [x\n---\n", &FrontmatterChange::default()).is_err());
    }
}
