use std::fmt;

use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RefEntity {
    Doc,
    User,
    Widget,
    Unknown(String),
}

impl RefEntity {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Doc => "doc",
            Self::User => "user",
            Self::Widget => "widget",
            Self::Unknown(s) => s,
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "doc" => Self::Doc,
            "user" => Self::User,
            "widget" => Self::Widget,
            other => Self::Unknown(other.to_string()),
        }
    }
}

impl fmt::Display for RefEntity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ref {
    pub entity: RefEntity,
    pub id: Uuid,
}

impl Ref {
    pub fn new(entity: RefEntity, id: Uuid) -> Self {
        Self { entity, id }
    }

    pub fn to_href(&self) -> String {
        format!("ref:{}:{}", self.entity, self.id)
    }
}

impl fmt::Display for Ref {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ref:{}:{}", self.entity, self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefStatus {
    Ok,
    Missing,
    Unauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRef {
    pub display: String,
    pub href: String,
    pub status: RefStatus,
    pub preview: Option<String>,
}
