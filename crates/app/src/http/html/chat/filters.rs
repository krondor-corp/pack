//! Askama custom filters for the chat templates.
//!
//! Brought into scope from `template.rs` (where `#[derive(Template)]` lives)
//! via `use super::filters;` — Askama resolves filter names against a
//! `filters` module visible at the derive site.

use pulldown_cmark::{html, Event, Options, Parser};

/// Render a markdown string to HTML. Used in `partials/chat/message.html`
/// as `{{ p.text|md|safe }}` so chat text from the user or assistant renders
/// code fences, lists, bold/italic, etc. pulldown-cmark escapes HTML in its
/// input by default, so `<script>` in the source becomes `&lt;script&gt;` in
/// the output — safe to pair with `|safe`.
///
/// Named `md` (not `markdown`) to avoid collision with Askama's optional
/// built-in `markdown` filter (feature-gated behind `with-comrak`).
pub fn md(s: &str) -> askama::Result<String> {
    // Demote any raw HTML events to plain text so `<script>` in the source
    // ends up escaped rather than passed through. Chat text is LLM-generated
    // and we don't want to trust it to embed safe markup.
    let parser = Parser::new_ext(s, Options::all()).map(|event| match event {
        Event::Html(h) | Event::InlineHtml(h) => Event::Text(h),
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, parser);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_basic_md() {
        let out = md("**bold** and `code`").unwrap();
        assert!(out.contains("<strong>bold</strong>"), "got {out}");
        assert!(out.contains("<code>code</code>"), "got {out}");
    }

    #[test]
    fn renders_code_fence() {
        let out = md("```\nfoo\n```").unwrap();
        assert!(out.contains("<pre>"), "got {out}");
        assert!(out.contains("foo"), "got {out}");
    }

    #[test]
    fn escapes_raw_html_in_source() {
        let out = md("<script>alert(1)</script>").unwrap();
        assert!(!out.contains("<script>"), "got {out}");
        assert!(out.contains("&lt;script&gt;"), "got {out}");
    }

    #[test]
    fn renders_list() {
        let out = md("- a\n- b").unwrap();
        assert!(out.contains("<ul>"), "got {out}");
        assert!(out.contains("<li>a</li>"), "got {out}");
    }
}
