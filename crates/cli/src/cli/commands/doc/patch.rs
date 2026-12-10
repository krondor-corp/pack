//! `pack doc patch <document> <find> <replace>` — replace a snippet.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Patch {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The text to find, exactly as it appears
    pub find: String,

    /// The text to put in its place
    pub replace: String,

    /// Text to skip past first, when `find` appears more than once
    #[arg(long)]
    pub jump: Option<String>,
}

impl Op for Patch {
    type Output = Json<api::ContentChange>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::PatchDocumentContent {
            document: api::DocumentRef::parse(&self.document),
            find: self.find.clone(),
            replace: self.replace.clone(),
            jump: self.jump.clone(),
        })?))
    }
}
