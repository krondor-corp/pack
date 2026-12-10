//! `pack hook prompt` — retrieval on every user message.
//!
//! A coding agent runs this when the user submits a prompt, with the event as
//! JSON on stdin. It searches Pack for passages matching the prompt and prints
//! them; the agent adds whatever a prompt hook prints to the model's context.
//!
//! It must never get in the user's way: any failure (no login, server down,
//! slow search, unreadable event) prints nothing and exits 0, so the prompt
//! goes through exactly as if the hook were not installed.

use std::convert::Infallible;
use std::fmt::{self, Display, Write as _};
use std::io::Read;
use std::time::Duration;

use clap::Args;
use pack_api::search::{ChunkHit, SearchChunks};
use serde::Deserialize;

use crate::cli::ctx::Ctx;
use crate::cli::op::Op;

/// A prompt shorter than this ("yes", "go on") has nothing to search for.
const MIN_PROMPT_CHARS: usize = 16;
/// A long prompt (a pasted log, say) is searched by its opening.
const MAX_QUERY_CHARS: usize = 1_000;
/// One passage never crowds the others out.
const MAX_PASSAGE_CHARS: usize = 1_500;

#[derive(Args)]
pub struct Prompt {
    /// How many passages to print at most
    #[arg(long, default_value_t = 5)]
    pub limit: u32,

    /// Only search documents carrying one of these tags
    #[arg(long)]
    pub tags: Vec<String>,

    /// Give up on the search after this long
    #[arg(long, default_value_t = 3_000)]
    pub timeout_ms: u64,

    /// Budget for everything printed. Claude Code truncates a hook's output
    /// past 10,000 characters.
    #[arg(long, default_value_t = 6_000)]
    pub max_chars: usize,
}

/// The part of a prompt-submit hook event this reads. Claude Code, Codex and
/// Gemini CLI all send the user's text as `prompt`.
#[derive(Deserialize)]
struct Event {
    prompt: Option<String>,
}

/// What the hook prints: the context block, or nothing.
pub struct Context(String);

impl Display for Context {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Op for Prompt {
    type Output = Context;
    type Error = Infallible;

    fn run(&self, ctx: &Ctx) -> Result<Context, Infallible> {
        let mut raw = String::new();
        if std::io::stdin().read_to_string(&mut raw).is_err() {
            return Ok(Context(String::new()));
        }
        let Some(query) = query_from_event(&raw) else {
            return Ok(Context(String::new()));
        };

        let search = SearchChunks {
            query,
            limit: Some(self.limit),
            tags: (!self.tags.is_empty()).then(|| self.tags.clone()),
            match_mode: None,
        };
        let timeout = Some(Duration::from_millis(self.timeout_ms));
        // Fail open: a hook that errors would put noise in front of every
        // prompt the user sends while Pack is unreachable.
        let hits = match ctx.call_typed_within(&search, timeout) {
            Ok(out) => out.hits,
            Err(_) => return Ok(Context(String::new())),
        };
        Ok(Context(render(&hits, self.max_chars)))
    }
}

/// The search query for a hook event, or `None` when there is nothing worth
/// searching for: an unreadable event, a slash command, a one-word reply.
fn query_from_event(raw: &str) -> Option<String> {
    let event: Event = serde_json::from_str(raw).ok()?;
    let prompt = event.prompt?;
    let prompt = prompt.trim();
    // A slash command arrives as typed, not as the text it expands to.
    if prompt.starts_with('/') || prompt.chars().count() < MIN_PROMPT_CHARS {
        return None;
    }
    Some(clip(prompt, MAX_QUERY_CHARS).to_string())
}

/// The first `max` characters of `text`.
fn clip(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The context block for `hits`, within `budget` characters; empty when no
/// passage fits or none was found.
fn render(hits: &[ChunkHit], budget: usize) -> String {
    const OPEN: &str = "<pack-context>\n\
Passages from the user's Pack knowledge base that matched this message. \
They were retrieved automatically and may be unrelated: use them only if \
they help. To read a whole document, use Pack's `get_document` tool or \
`pack doc get <path>`.\n";
    const CLOSE: &str = "</pack-context>";

    let mut out = String::from(OPEN);
    let mut printed = 0;
    for hit in hits {
        let mut block = format!("\n## {}", hit.path);
        if !hit.heading_path.is_empty() {
            let _ = write!(block, " > {}", hit.heading_path.join(" > "));
        }
        let body = hit.content.trim();
        let clipped = clip(body, MAX_PASSAGE_CHARS);
        let _ = write!(block, "\n\n{clipped}");
        if clipped.len() < body.len() {
            block.push_str(" […]");
        }
        block.push('\n');

        if out.chars().count() + block.chars().count() + CLOSE.len() > budget {
            break;
        }
        out.push_str(&block);
        printed += 1;
    }
    if printed == 0 {
        return String::new();
    }
    out.push_str(CLOSE);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str, heading: &[&str], content: &str) -> ChunkHit {
        ChunkHit {
            document_id: "00000000-0000-4000-8000-000000000000".into(),
            path: path.into(),
            heading_path: heading.iter().map(|h| h.to_string()).collect(),
            content: content.into(),
            score: 0.9,
        }
    }

    #[test]
    fn a_prompt_becomes_the_query() {
        let raw = r#"{"session_id":"s","prompt":"  how do we deploy the app server?  "}"#;
        assert_eq!(
            query_from_event(raw).as_deref(),
            Some("how do we deploy the app server?")
        );
    }

    #[test]
    fn nothing_worth_searching_for_yields_no_query() {
        for raw in [
            "not json",
            "{}",
            r#"{"prompt":null}"#,
            r#"{"prompt":"yes"}"#,
            r#"{"prompt":"/deploy staging right now please"}"#,
        ] {
            assert_eq!(query_from_event(raw), None, "{raw}");
        }
    }

    #[test]
    fn a_long_prompt_is_searched_by_its_opening() {
        let raw = serde_json::json!({ "prompt": "é".repeat(5_000) }).to_string();
        let query = query_from_event(&raw).unwrap();
        assert_eq!(query.chars().count(), MAX_QUERY_CHARS);
    }

    #[test]
    fn no_hits_prints_nothing() {
        assert_eq!(render(&[], 6_000), "");
    }

    #[test]
    fn hits_are_printed_with_where_they_came_from() {
        let out = render(
            &[
                hit(
                    "/ops/deploy.md",
                    &["Deploys", "Rollback"],
                    "Run kamal rollback.",
                ),
                hit("/notes/misc.md", &[], "Untitled passage."),
            ],
            6_000,
        );
        assert!(out.starts_with("<pack-context>"));
        assert!(out.ends_with("</pack-context>"));
        assert!(out.contains("## /ops/deploy.md > Deploys > Rollback\n\nRun kamal rollback."));
        assert!(out.contains("## /notes/misc.md\n\nUntitled passage."));
    }

    #[test]
    fn output_stays_within_the_budget() {
        let hits: Vec<ChunkHit> = (0..10)
            .map(|n| hit(&format!("/n/{n}.md"), &[], &"word ".repeat(400)))
            .collect();
        let out = render(&hits, 4_000);
        assert!(out.chars().count() <= 4_000, "{}", out.chars().count());
        // Each passage is clipped, so more than one still fits.
        assert!(out.matches("\n## ").count() >= 2);
        assert!(out.contains("[…]"));

        // A budget too small for any passage prints nothing, not a header.
        assert_eq!(render(&hits, 100), "");
    }
}
