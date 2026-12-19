//! Skill wire contracts, plus the rules every surface shares: which
//! documents are skills and what a skill's name may be.
//!
//! A user's skill is a markdown document named `<something>.skill.md`,
//! anywhere in their pack. The extension is reserved: a document with it is
//! a skill, and its frontmatter holds the skill's `name`, `description` and
//! whether it is `published`. The `<name>/SKILL.md` package an agent
//! expects is made when the skill is served.

pub mod list;
pub mod set;

pub use list::{ListSkills, ListSkillsOutput, SkillEntry, SkillSource, SkillStatus};
pub use set::SetSkill;

/// The reserved extension: a document named with it is a skill.
pub const EXTENSION: &str = ".skill.md";
/// The Agent Skills standard's limit on a skill's name.
pub const MAX_NAME_CHARS: usize = 64;
/// The Agent Skills standard's limit on a skill's description.
pub const MAX_DESCRIPTION_CHARS: usize = 1024;

/// Is this a skill name: kebab-case (`[a-z0-9]+(-[a-z0-9]+)*`), at most 64
/// characters?
pub fn is_valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_CHARS
        && !name.is_empty()
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

/// Is the document at `path` a skill: is it named with the reserved
/// extension, with something before it?
pub fn is_skill_path(path: &str) -> bool {
    file_stem(path).is_some()
}

/// A skill document's name without the extension: `trip-note` for
/// `/travel/trip-note.skill.md`. `None` when `path` is not a skill's.
pub fn file_stem(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    name.strip_suffix(EXTENSION).filter(|stem| !stem.is_empty())
}

/// Where a new skill goes, from what a person types: a name, optionally
/// under folders (`travel/trip-note`), with or without the extension.
/// Gives the document's path and the skill's name, or the message to show.
pub fn place(typed: &str) -> Result<(String, String), String> {
    let typed = typed.trim().trim_matches('/');
    let typed = typed
        .strip_suffix(EXTENSION)
        .or_else(|| typed.strip_suffix(".md"))
        .unwrap_or(typed);
    let (folders, name) = match typed.rsplit_once('/') {
        Some((folders, name)) => (Some(folders), name),
        None => (None, typed),
    };
    if !is_valid_name(name) {
        return Err("Lowercase letters, digits and single hyphens".to_string());
    }
    if folders.is_some_and(|f| f.split('/').any(|s| s.is_empty() || s == "." || s == "..")) {
        return Err("Not a folder path".to_string());
    }
    let path = match folders {
        Some(folders) => format!("/{folders}/{name}{EXTENSION}"),
        None => format!("/{name}{EXTENSION}"),
    };
    Ok((path, name.to_string()))
}

/// A new skill's document: its frontmatter, then a heading to write under.
/// It starts unpublished.
pub fn template(name: &str, description: &str) -> String {
    // A JSON string is a YAML double-quoted scalar: any description is safe.
    let description = serde_json::Value::String(description.trim().to_string());
    format!("---\nname: {name}\ndescription: {description}\npublished: false\n---\n\n# {name}\n\n")
}

/// Split a document that opens with a `---` block into that block, fences
/// included, and the text after it. `None` when it opens with none.
pub fn split_frontmatter(raw: &str) -> Option<(&str, &str)> {
    let mut lines = raw.split_inclusive('\n');
    let open = lines.next()?;
    if open.trim_end() != "---" {
        return None;
    }
    let mut offset = open.len();
    for line in lines {
        offset += line.len();
        if line.trim_end() == "---" {
            return Some(raw.split_at(offset));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_kebab_case() {
        for ok in ["pack", "fzf-picker", "a1-b2-c3"] {
            assert!(is_valid_name(ok), "{ok}");
        }
        let too_long = "a".repeat(65);
        for bad in ["", "-a", "a-", "a--b", "A", "a_b", "a/b", "a b", &too_long] {
            assert!(!is_valid_name(bad), "{bad}");
        }
    }

    #[test]
    fn the_extension_makes_a_skill() {
        assert!(is_skill_path("/trip-note.skill.md"));
        assert!(is_skill_path("/travel/japan/Trip Note.skill.md"));
        assert_eq!(file_stem("/travel/trip-note.skill.md"), Some("trip-note"));
        for other in [
            "/trip-note.md",
            "/.skill.md",
            "/skill.md",
            "/a.skill.md/b.md",
            "/a.skill",
        ] {
            assert!(!is_skill_path(other), "{other}");
        }
    }

    #[test]
    fn what_is_typed_places_a_skill() {
        assert_eq!(
            place("trip-note").unwrap(),
            ("/trip-note.skill.md".to_string(), "trip-note".to_string())
        );
        for typed in [
            "travel/trip-note",
            " /travel/trip-note.md ",
            "travel/trip-note.skill.md",
        ] {
            assert_eq!(
                place(typed).unwrap(),
                (
                    "/travel/trip-note.skill.md".to_string(),
                    "trip-note".to_string()
                ),
                "{typed}"
            );
        }
        for bad in [
            "",
            "/",
            "Trip Note",
            "travel//trip",
            "../trip",
            "travel/Trip",
        ] {
            assert!(place(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn frontmatter_splits_off_whole() {
        let raw = "---\nname: x\n---\n\n# x\n";
        assert_eq!(
            split_frontmatter(raw),
            Some(("---\nname: x\n---\n", "\n# x\n"))
        );
        assert_eq!(
            split_frontmatter("---\nname: x\n---"),
            Some(("---\nname: x\n---", ""))
        );
        assert_eq!(split_frontmatter("# x\n---\n"), None);
        assert_eq!(split_frontmatter("---\nnever closed\n"), None);

        let made = template("trip-note", "Has: a colon, and \"quotes\"");
        let (front, body) = split_frontmatter(&made).unwrap();
        assert!(front.contains("published: false"));
        assert_eq!(body, "\n# trip-note\n\n");
    }
}
