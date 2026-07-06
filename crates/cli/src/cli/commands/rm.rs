//! `pack rm <path>` — delete a document.

use clap::Args;
use pack_api::fs;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Rm {
    /// Absolute pg-fs path to remove
    pub path: String,

    /// Required to remove a folder that has children
    #[arg(long)]
    pub recursive: bool,
}

impl Op for Rm {
    type Output = Json<fs::FsRmOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            pack_api::fs::rm::NAME,
            &fs::FsRmInput {
                path: self.path.clone(),
                recursive: self.recursive,
            },
        )?;
        Ok(Json(out))
    }
}
