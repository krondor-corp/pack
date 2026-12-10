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
pub(super) struct HeadingMarker {
    pub(super) level: u32,
    pub(super) text: String,
    /// Byte offset where the heading starts in the source.
    pub(super) start: usize,
    /// Byte offset where the heading ends (content starts here).
    pub(super) end: usize,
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

pub(super) fn collect_headings(source: &str) -> Vec<HeadingMarker> {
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

/// One packing unit of an oversize section.
struct Unit {
    text: String,
    /// A fenced code block (a diagram, say) or a table: kept whole and
    /// verbatim, because its line structure is its meaning.
    atomic: bool,
}

/// Split content that exceeds `MAX_TOKENS` into ~`TARGET_TOKENS` chunks,
/// greedy packing. Prose packs by sentence; fenced code blocks and tables are
/// never cut or reflowed, so one larger than the budget is a chunk on its own.
fn split_oversize(content: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut buf = String::new();
    let mut buf_tokens = 0usize;
    let mut last_atomic = false;

    for unit in split_units(content) {
        let unit_tokens = estimate_tokens(&unit.text);

        if buf_tokens + unit_tokens > MAX_TOKENS && !buf.is_empty() {
            out.push(buf.trim().to_string());
            buf.clear();
            buf_tokens = 0;
        }

        if !buf.is_empty() {
            buf.push_str(if unit.atomic || last_atomic {
                "\n\n"
            } else {
                " "
            });
        }
        buf.push_str(unit.text.trim_matches('\n'));
        buf_tokens += unit_tokens;
        last_atomic = unit.atomic;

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

/// Cut content into packing units: each fenced code block, pipe table and
/// HTML table is one atomic unit; the prose between them is split into
/// sentences.
fn split_units(content: &str) -> Vec<Unit> {
    fn flush_prose(prose: &mut String, units: &mut Vec<Unit>) {
        for text in split_sentences(prose) {
            units.push(Unit {
                text,
                atomic: false,
            });
        }
        prose.clear();
    }

    let lines: Vec<&str> = content.lines().collect();
    let mut units = Vec::new();
    let mut prose = String::new();
    let mut i = 0;

    while i < lines.len() {
        let end = atomic_block_end(&lines, i);
        if end > i {
            flush_prose(&mut prose, &mut units);
            units.push(Unit {
                text: lines[i..end].join("\n"),
                atomic: true,
            });
            i = end;
        } else {
            prose.push_str(lines[i]);
            prose.push('\n');
            i += 1;
        }
    }
    flush_prose(&mut prose, &mut units);
    units
}

/// If an atomic block starts at `lines[start]`, the index one past its last
/// line; otherwise `start`.
fn atomic_block_end(lines: &[&str], start: usize) -> usize {
    let line = lines[start].trim_start();

    // Fenced code: runs to a closing fence of the same character and at
    // least the same length, or to the end of the section if never closed.
    for fence_char in ['`', '~'] {
        let fence_len = line.chars().take_while(|c| *c == fence_char).count();
        if fence_len >= 3 {
            let closes = |l: &str| {
                let t = l.trim();
                t.len() >= fence_len && t.chars().all(|c| c == fence_char)
            };
            return match lines[start + 1..].iter().position(|l| closes(l)) {
                Some(offset) => start + offset + 2,
                None => lines.len(),
            };
        }
    }

    // Pipe table: a run of two or more lines that each start with `|`.
    if line.starts_with('|') {
        let run = lines[start..]
            .iter()
            .take_while(|l| l.trim_start().starts_with('|'))
            .count();
        if run >= 2 {
            return start + run;
        }
    }

    // HTML table (the form that can merge cells): through its closing tag.
    if line.to_ascii_lowercase().starts_with("<table") {
        return match lines[start..]
            .iter()
            .position(|l| l.to_ascii_lowercase().contains("</table>"))
        {
            Some(offset) => start + offset + 1,
            None => lines.len(),
        };
    }

    start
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

    /// Enough prose to push a section past `MAX_TOKENS`.
    fn filler() -> String {
        "This sentence is here to fill the section up. ".repeat(120)
    }

    #[test]
    fn oversize_section_keeps_a_diagram_whole_and_verbatim() {
        let diagram = "```mermaid\nflowchart TD\n    A[Start] --> B{Is it ok?}\n\n    B -- Yes. Go --> C[Done]\n```";
        let src = format!("# Big\n\n{}\n\n{diagram}\n\n{}", filler(), filler());
        let chunks = chunk_markdown(&src);
        assert!(chunks.len() > 1);
        let holders: Vec<_> = chunks
            .iter()
            .filter(|c| c.content.contains("mermaid"))
            .collect();
        assert_eq!(holders.len(), 1, "the diagram is in exactly one chunk");
        assert!(holders[0].content.contains(diagram));
    }

    #[test]
    fn oversize_section_keeps_tables_whole_and_verbatim() {
        let pipe = "| Name | Note |\n| --- | --- |\n| a | First. Second. |\n| b | x |";
        let html = "<table>\n<tr><td rowspan=\"2\">Wide. Cell.</td><td>1</td></tr>\n\n<tr><td>2</td></tr>\n</table>";
        let src = format!(
            "# Big\n\n{}\n\n{pipe}\n\n{}\n\n{html}\n",
            filler(),
            filler()
        );
        let chunks = chunk_markdown(&src);
        assert!(chunks.iter().any(|c| c.content.contains(pipe)));
        assert!(chunks.iter().any(|c| c.content.contains(html)));
    }

    #[test]
    fn an_atomic_block_over_budget_is_one_chunk() {
        let rows = "| cell one | cell two |\n".repeat(400);
        let src = format!("# Big\n\nIntro sentence.\n\n{rows}\nOutro sentence.");
        let chunks = chunk_markdown(&src);
        let table_chunks = chunks
            .iter()
            .filter(|c| c.content.contains("| cell one |"))
            .count();
        assert_eq!(table_chunks, 1);
    }

    #[test]
    fn an_unclosed_fence_runs_to_the_end_of_the_section() {
        let units = split_units("Before.\n\n```\ncode. more.\n\nstill code");
        assert_eq!(units.len(), 2);
        assert!(units[1].atomic);
        assert!(units[1].text.ends_with("still code"));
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
