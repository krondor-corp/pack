pub mod definition;
pub mod parse;
pub mod validate;

use std::fmt;

use serde::{Deserialize, Serialize};

pub use definition::TagDefinition;
pub use parse::{parse, ParseError};
pub use validate::ValidateError;

/// A parsed, syntactically-valid tag name.
///
/// Newtype wrapper around `String` so call sites can't accidentally pass
/// an unvalidated name where a tag is expected. Every tag is user-defined —
/// there are no built-in tags and no typed prefixes.
///
/// A `Tag` value does not guarantee registry membership; for that, run it
/// through [`validate`] which checks `tag_definition`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, sqlx::Type,
)]
#[serde(into = "String", try_from = "String")]
#[sqlx(transparent)]
pub struct Tag(String);

impl Tag {
    /// Wrap a name already proven valid — ONLY for values read back from the
    /// database (every write path parses). Not for external input.
    pub(crate) fn trusted(name: String) -> Self {
        Self(name)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<Tag> for String {
    fn from(tag: Tag) -> Self {
        tag.0
    }
}

impl TryFrom<String> for Tag {
    type Error = ParseError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        parse(&value)
    }
}

impl AsRef<str> for Tag {
    fn as_ref(&self) -> &str {
        &self.0
    }
}
