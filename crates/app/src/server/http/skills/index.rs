//! `GET /.well-known/agent-skills/index.json` — the discovery index
//! (github.com/cloudflare/agent-skills-discovery-rfc, v0.2.0): every
//! built-in skill with its `SKILL.md` URL and digest.

use axum::Json;
use serde_json::{json, Value};

use super::skill_file_path;
use crate::skills::Skill;

/// Clients check this to know which version of the index they are reading.
const DISCOVERY_SCHEMA: &str = "https://schemas.agentskills.io/discovery/0.2.0/schema.json";

pub async fn handler() -> Json<Value> {
    let skills: Vec<Value> = Skill::builtin()
        .iter()
        .map(|skill| {
            json!({
                "name": skill.name(),
                "type": "skill-md",
                "description": skill.description(),
                // Path-absolute, resolved against the index's own URL.
                "url": skill_file_path(skill.name()),
                // Over the exact bytes `url` serves.
                "digest": skill.digest(),
            })
        })
        .collect();
    Json(json!({ "$schema": DISCOVERY_SCHEMA, "skills": skills }))
}
