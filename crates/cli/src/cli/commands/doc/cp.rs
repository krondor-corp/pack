//! `pack doc cp <document> <new-path>` — copy a document.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Cp {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The path of the copy
    pub new_path: String,
}

impl Op for Cp {
    type Output = Json<api::DocumentSummary>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::CopyDocument {
            document: api::DocumentRef::parse(&self.document),
            new_path: self.new_path.clone(),
        })?))
    }
}
