use std::fmt;
use std::ops::Deref;

use serde::{Deserialize, Serialize};

/// A normalized virtual-filesystem path.
///
/// Always starts with `/`, has no trailing slash (except root), no `.` or `..`
/// segments, and no consecutive slashes. Constructed via `FsPath::new` which
/// validates and normalizes the input.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FsPath(String);

impl FsPath {
    /// Create a new `FsPath` by normalizing the input.
    pub fn new(raw: &str) -> Result<Self, String> {
        normalize(raw).map(Self)
    }

    /// The root path `/`.
    pub fn root() -> Self {
        Self("/".to_string())
    }

    /// The inner normalized string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// File name component (last segment).
    pub fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// Parent path. Returns `None` for root `/`.
    pub fn parent(&self) -> Option<FsPath> {
        parent(&self.0).map(FsPath)
    }

    /// All ancestor paths from root to the parent of this path.
    pub fn ancestors(&self) -> Vec<FsPath> {
        ancestors(&self.0).into_iter().map(FsPath).collect()
    }

    /// Consume into the inner `String`.
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl Deref for FsPath {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for FsPath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FsPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for FsPath {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        Self::new(&s)
    }
}

impl From<FsPath> for String {
    fn from(p: FsPath) -> Self {
        p.0
    }
}

// sqlx support — stored as TEXT in Postgres
impl sqlx::Type<sqlx::Postgres> for FsPath {
    fn type_info() -> sqlx::postgres::PgTypeInfo {
        <String as sqlx::Type<sqlx::Postgres>>::type_info()
    }
}

impl<'r> sqlx::Decode<'r, sqlx::Postgres> for FsPath {
    fn decode(value: sqlx::postgres::PgValueRef<'r>) -> Result<Self, sqlx::error::BoxDynError> {
        let s = <String as sqlx::Decode<sqlx::Postgres>>::decode(value)?;
        // DB values are already normalized; wrap directly
        Ok(FsPath(s))
    }
}

impl sqlx::Encode<'_, sqlx::Postgres> for FsPath {
    fn encode_by_ref(
        &self,
        buf: &mut sqlx::postgres::PgArgumentBuffer,
    ) -> Result<sqlx::encode::IsNull, sqlx::error::BoxDynError> {
        <String as sqlx::Encode<sqlx::Postgres>>::encode_by_ref(&self.0, buf)
    }
}

// --- Normalization internals ---

fn normalize(path: &str) -> Result<String, String> {
    if path.is_empty() {
        return Err("path cannot be empty".into());
    }

    let mut segments: Vec<&str> = Vec::new();

    for segment in path.split('/') {
        match segment {
            "" | "." => continue,
            ".." => {
                segments.pop();
            }
            s => segments.push(s),
        }
    }

    if segments.is_empty() {
        return Ok("/".to_string());
    }

    Ok(format!("/{}", segments.join("/")))
}

fn parent(path: &str) -> Option<String> {
    if path == "/" {
        return None;
    }
    match path.rfind('/') {
        Some(0) => Some("/".to_string()),
        Some(idx) => Some(path[..idx].to_string()),
        None => None,
    }
}

fn ancestors(path: &str) -> Vec<String> {
    if path == "/" {
        return vec![];
    }

    let mut result = Vec::new();
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();

    let mut current = String::new();
    for segment in &segments[..segments.len().saturating_sub(1)] {
        current.push('/');
        current.push_str(segment);
        result.push(current.clone());
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize() {
        assert_eq!(FsPath::new("/a/b/c").unwrap().as_str(), "/a/b/c");
        assert_eq!(FsPath::new("/a//b/c").unwrap().as_str(), "/a/b/c");
        assert_eq!(FsPath::new("/a/./b/c").unwrap().as_str(), "/a/b/c");
        assert_eq!(FsPath::new("/a/b/../c").unwrap().as_str(), "/a/c");
        assert_eq!(FsPath::new("/").unwrap().as_str(), "/");
        assert_eq!(FsPath::new("a/b/c").unwrap().as_str(), "/a/b/c");
        assert!(FsPath::new("").is_err());
    }

    #[test]
    fn test_parent() {
        assert_eq!(
            FsPath::new("/a/b/c").unwrap().parent().unwrap().as_str(),
            "/a/b"
        );
        assert_eq!(FsPath::new("/a").unwrap().parent().unwrap().as_str(), "/");
        assert!(FsPath::new("/").unwrap().parent().is_none());
    }

    #[test]
    fn test_ancestors() {
        let p = FsPath::new("/a/b/c").unwrap();
        let ancestors = p.ancestors();
        let anc: Vec<&str> = ancestors.iter().map(|a| a.as_str()).collect();
        assert_eq!(anc, vec!["/a", "/a/b"]);
        assert!(FsPath::new("/a").unwrap().ancestors().is_empty());
        assert!(FsPath::root().ancestors().is_empty());
    }
}
