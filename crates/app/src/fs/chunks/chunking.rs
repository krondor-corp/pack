//! Structure-aware markdown chunking.
//!
//! Splits a document into chunks along heading boundaries, carrying the
//! heading path as metadata. Sections over 800 estimated tokens are
//! sub-split on sentence boundaries into ~500-token windows.
//!
//! Token counts are estimated via a word-count heuristic (words × 1.3),
//! avoiding a tiktoken dependency. This is accurate enough for chunking
//! decisions even if not exact against any specific tokenizer.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

const TARGET_TOKENS: usize = 500;
const MAX_TOKENS: usize = 800;
const WORD_TO_TOKEN_RATIO: f32 = 1.3;

/// A chunk of a markdown document ready for embedding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// 0-based order within the document.
    pub position: usize,
    /// Ancestor heading chain, innermost last. Empty for heading-less prelude.
    pub heading_path: Vec<String>,
    /// Text to embed. Includes the section's own heading for self-contained context.
    pub content: String,
}

/// Estimate token count for a piece of text using word count × 1.3.
pub fn estimate_tokens(text: &str) -> usize {
    let words = text.split_whitespace().count();
    (words as f32 * WORD_TO_TOKEN_RATIO).ceil() as usize
}

fn level_num(level: HeadingLevel) -> u32 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

#[derive(Debug)]
struct HeadingMarker {
    level: u32,
    text: String,
    /// Byte offset where the heading starts in the source.
    start: usize,
    /// Byte offset where the heading ends (content starts here).
    end: usize,
}

#[derive(Debug, Clone)]
struct Section {
    heading_path: Vec<String>,
    content: String,
}

/// Chunk a markdown document.
///
/// Strategy:
/// 1. Parse headings and their byte ranges.
/// 2. Split the document into sections by heading, preserving a heading path stack.
/// 3. Any prelude before the first heading becomes a section with empty path.
/// 4. Sections over `MAX_TOKENS` are sub-split on sentence boundaries into
///    chunks targeting `TARGET_TOKENS`.
pub fn chunk_markdown(source: &str) -> Vec<Chunk> {
    let sections = split_into_sections(source);

    let mut chunks: Vec<Chunk> = Vec::new();
    for section in sections {
        if estimate_tokens(&section.content) <= MAX_TOKENS {
            if section.content.trim().is_empty() {
                continue;
            }
            chunks.push(Chunk {
                position: chunks.len(),
                heading_path: section.heading_path,
                content: section.content,
            });
        } else {
            for body in split_oversize(&section.content) {
                if body.trim().is_empty() {
                    continue;
                }
                chunks.push(Chunk {
                    position: chunks.len(),
                    heading_path: section.heading_path.clone(),
                    content: body,
                });
            }
        }
    }
    chunks
}

fn collect_headings(source: &str) -> Vec<HeadingMarker> {
    let parser = Parser::new_ext(source, Options::all()).into_offset_iter();
    let mut headings = Vec::new();
    let mut iter = parser;
    while let Some((event, range)) = iter.next() {
        if let Event::Start(Tag::Heading { level, .. }) = event {
            let start = range.start;
            let mut text = String::new();
            let mut end = range.end;
            for (ev, r) in iter.by_ref() {
                match ev {
                    Event::Text(t) => text.push_str(&t),
                    Event::Code(t) => text.push_str(&t),
                    Event::End(TagEnd::Heading(_)) => {
                        end = r.end;
                        break;
                    }
                    _ => {}
                }
            }
            headings.push(HeadingMarker {
                level: level_num(level),
                text: text.trim().to_string(),
                start,
                end,
            });
        }
    }
    headings
}

fn split_into_sections(source: &str) -> Vec<Section> {
    let headings = collect_headings(source);
    let mut sections = Vec::new();

    if headings.is_empty() {
        let content = source.trim();
        if !content.is_empty() {
            sections.push(Section {
                heading_path: Vec::new(),
                content: content.to_string(),
            });
        }
        return sections;
    }

    let prelude = source[..headings[0].start].trim();
    if !prelude.is_empty() {
        sections.push(Section {
            heading_path: Vec::new(),
            content: prelude.to_string(),
        });
    }

    let mut stack: Vec<(u32, String)> = Vec::new();
    for (i, h) in headings.iter().enumerate() {
        while matches!(stack.last(), Some((l, _)) if *l >= h.level) {
            stack.pop();
        }
        stack.push((h.level, h.text.clone()));

        let content_end = headings.get(i + 1).map(|n| n.start).unwrap_or(source.len());
        let body = source[h.end..content_end].trim();
        let hashes = "#".repeat(h.level as usize);
        let content = if body.is_empty() {
            format!("{hashes} {}", h.text)
        } else {
            format!("{hashes} {}\n\n{body}", h.text)
        };

        let heading_path: Vec<String> = stack.iter().map(|(_, t)| t.clone()).collect();
        sections.push(Section {
            heading_path,
            content,
        });
    }

    sections
}

/// Split content that exceeds `MAX_TOKENS` into ~`TARGET_TOKENS` chunks on
/// sentence boundaries, greedy packing.
fn split_oversize(content: &str) -> Vec<String> {
    let units = split_sentences(content);
    let mut out: Vec<String> = Vec::new();
    let mut buf = String::new();
    let mut buf_tokens = 0usize;

    for unit in units {
        let unit_tokens = estimate_tokens(&unit);

        if buf_tokens + unit_tokens > MAX_TOKENS && !buf.is_empty() {
            out.push(buf.trim().to_string());
            buf.clear();
            buf_tokens = 0;
        }

        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(unit.trim());
        buf_tokens += unit_tokens;

        if buf_tokens >= TARGET_TOKENS {
            out.push(buf.trim().to_string());
            buf.clear();
            buf_tokens = 0;
        }
    }

    if !buf.trim().is_empty() {
        out.push(buf.trim().to_string());
    }
    out
}

/// Very simple sentence splitter: paragraph breaks first, then `.` / `!` / `?`
/// followed by whitespace. Good enough for chunking heuristics; we don't need
/// linguistic accuracy.
fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for paragraph in text.split("\n\n") {
        let para = paragraph.trim();
        if para.is_empty() {
            continue;
        }
        let mut current = String::new();
        let mut chars = para.chars().peekable();
        while let Some(c) = chars.next() {
            current.push(c);
            if matches!(c, '.' | '!' | '?') {
                if let Some(&next) = chars.peek() {
                    if next.is_whitespace() {
                        let trimmed = current.trim().to_string();
                        if !trimmed.is_empty() {
                            out.push(trimmed);
                        }
                        current.clear();
                    }
                }
            }
        }
        let trimmed = current.trim().to_string();
        if !trimmed.is_empty() {
            out.push(trimmed);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_word_count_heuristic() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("one two three"), 4); // 3 * 1.3 = 3.9 → 4
    }

    #[test]
    fn flat_document_no_headings() {
        let src = "This is a plain paragraph.\n\nAnother paragraph here.";
        let chunks = chunk_markdown(src);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].heading_path.is_empty());
        assert_eq!(chunks[0].position, 0);
        assert!(chunks[0].content.contains("plain paragraph"));
        assert!(chunks[0].content.contains("Another paragraph"));
    }

    #[test]
    fn simple_heading_tree() {
        let src = "# Root\n\nIntro.\n\n## Child A\n\nA body.\n\n## Child B\n\nB body.";
        let chunks = chunk_markdown(src);
        assert_eq!(chunks.len(), 3);

        assert_eq!(chunks[0].heading_path, vec!["Root".to_string()]);
        assert!(chunks[0].content.contains("Intro."));

        assert_eq!(
            chunks[1].heading_path,
            vec!["Root".to_string(), "Child A".to_string()]
        );
        assert!(chunks[1].content.contains("A body."));

        assert_eq!(
            chunks[2].heading_path,
            vec!["Root".to_string(), "Child B".to_string()]
        );
        assert!(chunks[2].content.contains("B body."));
    }

    #[test]
    fn nested_headings_build_correct_path() {
        let src = "# A\n\n## B\n\n### C\n\nDeep.\n\n## D\n\nFlat again.";
        let chunks = chunk_markdown(src);

        let paths: Vec<&Vec<String>> = chunks.iter().map(|c| &c.heading_path).collect();
        assert_eq!(paths[0], &vec!["A".to_string()]);
        assert_eq!(paths[1], &vec!["A".to_string(), "B".to_string()]);
        assert_eq!(
            paths[2],
            &vec!["A".to_string(), "B".to_string(), "C".to_string()]
        );
        assert_eq!(paths[3], &vec!["A".to_string(), "D".to_string()]);
    }

    #[test]
    fn prelude_before_first_heading_is_own_chunk() {
        let src = "Prelude paragraph with context.\n\n# First\n\nBody.";
        let chunks = chunk_markdown(src);
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].heading_path.is_empty());
        assert!(chunks[0].content.starts_with("Prelude"));
        assert_eq!(chunks[1].heading_path, vec!["First".to_string()]);
    }

    #[test]
    fn mixed_content_code_blocks_and_lists_preserved() {
        let src = "# Title\n\nSome prose.\n\n- item 1\n- item 2\n\n```rust\nfn main() {}\n```\n";
        let chunks = chunk_markdown(src);
        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].content.contains("- item 1"));
        assert!(chunks[0].content.contains("```rust"));
        assert!(chunks[0].content.contains("fn main()"));
    }

    #[test]
    fn oversize_section_sub_splits_on_sentences() {
        let sentence = "This is a sentence with exactly ten total words here total. ";
        // Ensure > 800 tok: 800 / (10 * 1.3) ≈ 62 repeats. Use 100 to be safe.
        let body: String = sentence.repeat(100);
        let src = format!("# Big\n\n{body}");

        let chunks = chunk_markdown(&src);

        assert!(
            chunks.len() > 1,
            "oversize section should split into multiple chunks, got {}",
            chunks.len()
        );
        for chunk in &chunks {
            assert_eq!(chunk.heading_path, vec!["Big".to_string()]);
            assert!(
                estimate_tokens(&chunk.content) <= MAX_TOKENS + estimate_tokens(sentence),
                "chunk exceeds max tokens + one sentence slop"
            );
        }
        // Positions are strictly increasing from 0
        for (i, chunk) in chunks.iter().enumerate() {
            assert_eq!(chunk.position, i);
        }
    }

    #[test]
    fn sentence_splitter_handles_punctuation() {
        let out = split_sentences("One. Two! Three? Four.");
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn heading_path_resets_across_h1_siblings() {
        let src = "# A\n\nA body.\n\n# B\n\nB body.";
        let chunks = chunk_markdown(src);
        assert_eq!(chunks[0].heading_path, vec!["A".to_string()]);
        assert_eq!(chunks[1].heading_path, vec!["B".to_string()]);
    }
}
