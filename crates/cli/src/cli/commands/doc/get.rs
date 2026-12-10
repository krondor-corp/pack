//! `pack doc get <document>` — read a document.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Get {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,
}

impl Op for Get {
    type Output = Json<api::GetDocumentOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::GetDocument {
            document: api::DocumentRef::parse(&self.document),
        })?))
    }
}
