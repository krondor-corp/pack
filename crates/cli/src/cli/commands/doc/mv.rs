//! `pack doc mv <document> <new-path>` — move or rename a document or folder.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Mv {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The path to move or rename it to
    pub new_path: String,
}

impl Op for Mv {
    type Output = Json<api::Entry>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::Mv {
            document: api::DocumentRef::parse(&self.document),
            new_path: self.new_path.clone(),
        })?))
    }
}
