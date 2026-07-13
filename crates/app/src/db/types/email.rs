use std::fmt;

use serde::{Deserialize, Serialize};

/// A validated, normalized email address.
///
/// A light db type: parse at the boundary (OAuth callback, seed, JWT
/// claims), carry the proof everywhere else — `User` storage and lookups
/// take `&Email`, so an unvalidated string can't reach a query.
/// Construction trims and lowercases, so case/whitespace variants of one
/// address can't mint duplicate users. Round-trips sqlx as TEXT via
/// `#[sqlx(transparent)]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(into = "String", try_from = "String")]
#[sqlx(transparent)]
pub struct Email(String);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid email address: {0:?}")]
pub struct EmailError(String);

impl Email {
    /// Parse + normalize (trim, ASCII-lowercase). Validation is RFC-grade via
    /// the `email_address` crate — don't hand-roll address grammar.
    pub fn parse(raw: &str) -> Result<Self, EmailError> {
        let normalized = raw.trim().to_ascii_lowercase();
        if email_address::EmailAddress::is_valid(&normalized) {
            Ok(Self(normalized))
        } else {
            Err(EmailError(raw.to_string()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for Email {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::str::FromStr for Email {
    type Err = EmailError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl TryFrom<String> for Email {
    type Error = EmailError;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::parse(&s)
    }
}

impl From<Email> for String {
    fn from(e: Email) -> Self {
        e.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes() {
        let e = Email::parse("  Al@Krondor.ORG ").unwrap();
        assert_eq!(e.as_str(), "al@krondor.org");
    }

    #[test]
    fn rejects_garbage() {
        for bad in ["", "not-an-email", "a@", "@b", "a b@c.com"] {
            assert!(Email::parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }
}
