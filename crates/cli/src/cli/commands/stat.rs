//! `pack stat <path>` — metadata without content.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Stat {
    /// Absolute pg-fs path
    pub path: String,
}

impl Op for Stat {
    type Output = Json<fs::FsStatOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::FS_STAT,
            &fs::FsStatInput {
                path: self.path.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
