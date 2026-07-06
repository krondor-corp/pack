use super::Tag;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("tag is empty")]
    Empty,
    #[error("tag contains whitespace: {0:?}")]
    Whitespace(String),
    #[error("tag exceeds 64 characters: {0:?}")]
    TooLong(String),
    #[error("namespaced tag needs both sides, like 'project:pack': {0:?}")]
    BadNamespace(String),
}

const MAX_LEN: usize = 64;

/// Parse a raw string into a syntactically-valid [`Tag`].
///
/// Rules: non-empty, no whitespace, at most 64 characters, and if the name is
/// namespaced (`namespace:value`) both sides of the first `:` must be
/// non-empty — namespaces are derived from this prefix, so `:pack` or
/// `project:` would corrupt namespace grouping/rename.
/// Registry membership is checked separately via [`super::validate`].
pub fn parse(raw: &str) -> Result<Tag, ParseError> {
    if raw.is_empty() {
        return Err(ParseError::Empty);
    }
    if raw.chars().any(char::is_whitespace) {
        return Err(ParseError::Whitespace(raw.to_string()));
    }
    if raw.len() > MAX_LEN {
        return Err(ParseError::TooLong(raw.to_string()));
    }
    if let Some((namespace, value)) = raw.split_once(':') {
        if namespace.is_empty() || value.is_empty() {
            return Err(ParseError::BadNamespace(raw.to_string()));
        }
    }
    Ok(Tag(raw.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_name() {
        assert_eq!(parse("email").unwrap().as_str(), "email");
        assert_eq!(parse("my-custom-tag").unwrap().as_str(), "my-custom-tag");
    }

    #[test]
    fn allows_mixed_case_and_symbols() {
        // Users own the namespace — we don't rewrite or reject on style.
        assert_eq!(parse("Q1-Launch").unwrap().as_str(), "Q1-Launch");
        assert_eq!(parse("brand/voice").unwrap().as_str(), "brand/voice");
    }

    #[test]
    fn rejects_empty() {
        assert_eq!(parse(""), Err(ParseError::Empty));
    }

    #[test]
    fn rejects_whitespace() {
        assert!(matches!(parse("has space"), Err(ParseError::Whitespace(_))));
        assert!(matches!(parse("tab\there"), Err(ParseError::Whitespace(_))));
        assert!(matches!(
            parse("line\nbreak"),
            Err(ParseError::Whitespace(_))
        ));
    }

    #[test]
    fn rejects_too_long() {
        let long = "x".repeat(MAX_LEN + 1);
        assert!(matches!(parse(&long), Err(ParseError::TooLong(_))));
    }

    #[test]
    fn namespaced_needs_both_sides() {
        assert_eq!(parse("project:pack").unwrap().as_str(), "project:pack");
        // Only the FIRST colon splits namespace from value.
        assert_eq!(parse("a:b:c").unwrap().as_str(), "a:b:c");
        assert!(matches!(parse(":pack"), Err(ParseError::BadNamespace(_))));
        assert!(matches!(
            parse("project:"),
            Err(ParseError::BadNamespace(_))
        ));
        assert!(matches!(parse(":"), Err(ParseError::BadNamespace(_))));
    }

    #[test]
    fn roundtrips_through_string() {
        for raw in ["email", "Q1", "brand-voice", "custom_tag"] {
            let tag = parse(raw).unwrap();
            assert_eq!(tag.to_string(), raw);
        }
    }
}
