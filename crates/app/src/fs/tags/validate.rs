use std::collections::HashSet;

use uuid::Uuid;

use super::{parse, ParseError, Tag};
use crate::db::Database;
use crate::fs::tags::TagDefinition;

/// Errors from registry-level tag validation.
#[derive(Debug, thiserror::Error)]
pub enum ValidateError {
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("unknown tag: {0:?} — tags must be registered in tag_definition before use")]
    Unknown(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

/// Validate a batch of raw tag strings against the user's tag registry.
///
/// Steps: parse each string, dedup, then verify every name maps to an
/// active (non-archived) row in `tag_definition` owned by `user_id`.
/// Unknown tags are rejected — there is no auto-create.
pub async fn validate(
    raw_tags: &[String],
    user_id: Uuid,
    db: &Database,
) -> Result<Vec<Tag>, ValidateError> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut parsed: Vec<Tag> = Vec::with_capacity(raw_tags.len());

    for raw in raw_tags {
        let tag = parse(raw)?;
        if seen.insert(tag.as_str().to_string()) {
            parsed.push(tag);
        }
    }

    if parsed.is_empty() {
        return Ok(parsed);
    }

    let names: Vec<&str> = parsed.iter().map(|t| t.as_str()).collect();
    let known = TagDefinition::exists_batch(&names, user_id, db).await?;

    for tag in &parsed {
        if !known.contains(tag.as_str()) {
            return Err(ValidateError::Unknown(tag.as_str().to_string()));
        }
    }

    Ok(parsed)
}
