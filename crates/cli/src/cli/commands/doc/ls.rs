//! `pack doc ls [path]` — browse a folder.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Ls {
    /// The folder to look in; the root when omitted
    pub path: Option<String>,

    /// List the whole subtree
    #[arg(long)]
    pub deep: bool,
}

impl Op for Ls {
    type Output = Json<api::LsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::Ls {
            path: self.path.clone(),
            deep: self.deep,
        })?))
    }
}
