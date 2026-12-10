//! Addressing a Markdown document's content by heading, for edits that touch
//! one section and leave the rest alone.
//!
//! A section is a heading and everything under it, up to the next heading of
//! the same or a higher level (so it includes its subsections). It is named
//! by its heading path, outermost first, as chunks report it. A shorter path
//! is accepted when it names exactly one section.

use super::chunking::collect_headings;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SectionError {
    #[error("a heading is required")]
    EmptyPath,
    #[error("no section with heading {0}")]
    NotFound(String),
    #[error("heading {1} matches {0} sections — give the full heading path")]
    Ambiguous(usize, String),
}

/// Byte offsets of one section within its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    /// Where the heading line starts.
    pub heading_start: usize,
    /// Where the body starts, just after the heading line.
    pub body_start: usize,
    /// Where the section ends: the next heading of the same or a higher
    /// level, or the end of the document.
    pub end: usize,
}

/// Find the one section whose heading path ends with `path`.
pub fn find_section(source: &str, path: &[String]) -> Result<Section, SectionError> {
    let wanted: Vec<&str> = path
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return Err(SectionError::EmptyPath);
    }

    let headings = collect_headings(source);
    let mut stack: Vec<(u32, &str)> = Vec::new();
    let mut matches: Vec<usize> = Vec::new();
    for (i, heading) in headings.iter().enumerate() {
        while stack
            .last()
            .is_some_and(|(level, _)| *level >= heading.level)
        {
            stack.pop();
        }
        stack.push((heading.level, heading.text.as_str()));
        if stack.len() >= wanted.len()
            && stack[stack.len() - wanted.len()..]
                .iter()
                .map(|(_, text)| *text)
                .eq(wanted.iter().copied())
        {
            matches.push(i);
        }
    }

    let shown = wanted.join(" > ");
    let index = match matches.as_slice() {
        [] => return Err(SectionError::NotFound(shown)),
        [one] => *one,
        many => return Err(SectionError::Ambiguous(many.len(), shown)),
    };

    let heading = &headings[index];
    let end = headings[index + 1..]
        .iter()
        .find(|next| next.level <= heading.level)
        .map(|next| next.start)
        .unwrap_or(source.len());
    Ok(Section {
        heading_start: heading.start,
        body_start: heading.end.min(end),
        end,
    })
}

/// Insert `content` as its own block at byte offset `at`, separated from
/// what surrounds it by a blank line.
pub fn insert_block(source: &str, at: usize, content: &str) -> String {
    let (before, after) = source.split_at(at);
    let block = content.trim_matches('\n');

    let mut out = String::with_capacity(source.len() + block.len() + 4);
    out.push_str(before.trim_end_matches('\n'));
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(block);
    out.push('\n');
    let rest = after.trim_start_matches('\n');
    if !rest.is_empty() {
        out.push('\n');
        out.push_str(rest);
    }
    out
}

/// Insert `content` directly below the heading named by `path`.
pub fn insert_after_heading(
    source: &str,
    path: &[String],
    content: &str,
) -> Result<String, SectionError> {
    let section = find_section(source, path)?;
    Ok(insert_block(source, section.body_start, content))
}

/// Replace the body under the heading named by `path`, keeping the heading.
/// With `content` of `None`, remove the heading and its body.
pub fn replace_section(
    source: &str,
    path: &[String],
    content: Option<&str>,
) -> Result<String, SectionError> {
    let section = find_section(source, path)?;
    let rest = &source[section.end..];

    Ok(match content {
        Some(body) => {
            let kept = format!("{}{}", &source[..section.body_start], rest);
            insert_block(&kept, section.body_start, body)
        }
        None => {
            let mut out = source[..section.heading_start].to_string();
            if rest.is_empty() {
                let trimmed = out.trim_end_matches('\n').len();
                out.truncate(trimmed);
                if !out.is_empty() {
                    out.push('\n');
                }
            } else {
                out.push_str(rest);
            }
            out
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str =
        "intro\n\n# A\n\na body\n\n## Notes\n\na notes\n\n# B\n\nb body\n\n## Notes\n\nb notes\n";

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_section_runs_to_the_next_heading_of_its_level() {
        let section = find_section(DOC, &path(&["A"])).unwrap();
        assert_eq!(
            &DOC[section.heading_start..section.end],
            "# A\n\na body\n\n## Notes\n\na notes\n\n"
        );
        assert!(DOC[section.body_start..].trim_start().starts_with("a body"));
    }

    #[test]
    fn a_short_path_must_be_unambiguous() {
        assert_eq!(
            find_section(DOC, &path(&["Notes"])),
            Err(SectionError::Ambiguous(2, "Notes".into()))
        );
        assert!(find_section(DOC, &path(&["B", "Notes"])).is_ok());
        assert_eq!(
            find_section(DOC, &path(&["Missing"])),
            Err(SectionError::NotFound("Missing".into()))
        );
        assert_eq!(find_section(DOC, &[]), Err(SectionError::EmptyPath));
    }

    #[test]
    fn insert_after_heading_lands_directly_below_it() {
        let out = insert_after_heading(DOC, &path(&["B"]), "new line").unwrap();
        assert!(out.contains("# B\n\nnew line\n\nb body\n"), "{out}");
        assert!(out.starts_with("intro\n\n# A\n\na body\n"));
    }

    #[test]
    fn insert_block_at_the_edges() {
        assert_eq!(insert_block("", 0, "x"), "x\n");
        assert_eq!(insert_block("a\n", 0, "x\n"), "x\n\na\n");
        assert_eq!(insert_block("a", 1, "x"), "a\n\nx\n");
        assert_eq!(insert_block("a\n\n\n", 4, "\nx\n\n"), "a\n\nx\n");
    }

    #[test]
    fn replace_section_keeps_the_heading_and_the_rest() {
        let out = replace_section(DOC, &path(&["A", "Notes"]), Some("rewritten")).unwrap();
        assert_eq!(
            out,
            "intro\n\n# A\n\na body\n\n## Notes\n\nrewritten\n\n# B\n\nb body\n\n## Notes\n\nb notes\n"
        );
    }

    #[test]
    fn replace_section_takes_its_subsections_with_it() {
        let out = replace_section(DOC, &path(&["A"]), Some("only this")).unwrap();
        assert!(
            out.starts_with("intro\n\n# A\n\nonly this\n\n# B\n"),
            "{out}"
        );
    }

    #[test]
    fn deleting_a_section_removes_its_heading() {
        let out = replace_section(DOC, &path(&["A"]), None).unwrap();
        assert_eq!(out, "intro\n\n# B\n\nb body\n\n## Notes\n\nb notes\n");
        let out = replace_section(DOC, &path(&["B"]), None).unwrap();
        assert_eq!(out, "intro\n\n# A\n\na body\n\n## Notes\n\na notes\n");
    }

    #[test]
    fn a_heading_inside_a_code_block_is_not_a_section() {
        let doc = "# Real\n\n```\n# Not a heading\n```\n";
        assert!(find_section(doc, &path(&["Not a heading"])).is_err());
        assert!(find_section(doc, &path(&["Real"])).is_ok());
    }
}
