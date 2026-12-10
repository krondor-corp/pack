//! `pack doc replace <document> <content>` — replace the whole content.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Replace {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The complete new content (markdown)
    pub content: String,
}

impl Op for Replace {
    type Output = Json<api::ContentChange>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::ReplaceDocumentContent {
            document: api::DocumentRef::parse(&self.document),
            content: self.content.clone(),
        })?))
    }
}
