//! `pack cat <path>` — read a document.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Cat {
    /// Absolute pg-fs path of the document
    pub path: String,
}

impl Op for Cat {
    type Output = Json<fs::FsCatOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::FS_CAT,
            &fs::FsCatInput {
                path: self.path.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
