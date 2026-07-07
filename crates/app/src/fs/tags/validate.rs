use super::ParseError;

/// Errors from registry-level tag validation. `Unknown` is raised by
/// `FsNode::set_tags` when a proof-carrying [`super::Tag`] has no active
/// `tag_definition` row — there is no auto-create.
#[derive(Debug, thiserror::Error)]
pub enum ValidateError {
    #[error(transparent)]
    Parse(#[from] ParseError),
    #[error("unknown tag: {0:?} — tags must be registered in tag_definition before use")]
    Unknown(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}
