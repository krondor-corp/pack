//! `pack doc update <document>` — change tags or lock state.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Update {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// Replace the tag set with these tags
    #[arg(long)]
    pub tags: Vec<String>,

    /// Remove every tag
    #[arg(long, conflicts_with = "tags")]
    pub clear_tags: bool,

    /// Lock the document against edits and removal
    #[arg(long, conflicts_with = "unlock")]
    pub lock: bool,

    /// Unlock the document
    #[arg(long)]
    pub unlock: bool,
}

impl Op for Update {
    type Output = Json<api::UpdateDocumentOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let tags = if self.clear_tags {
            Some(Vec::new())
        } else {
            (!self.tags.is_empty()).then(|| self.tags.clone())
        };
        let locked = match (self.lock, self.unlock) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        };
        Ok(Json(ctx.call_typed(&api::UpdateDocument {
            document: api::DocumentRef::parse(&self.document),
            tags,
            locked,
        })?))
    }
}
