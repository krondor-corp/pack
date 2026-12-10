//! `pack doc rm <document>` — remove a document, or a folder with `--recursive`.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Rm {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// Remove a folder with everything in it
    #[arg(long, short)]
    pub recursive: bool,
}

impl Op for Rm {
    type Output = Json<api::RmOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::Rm {
            document: api::DocumentRef::parse(&self.document),
            recursive: self.recursive,
        })?))
    }
}
