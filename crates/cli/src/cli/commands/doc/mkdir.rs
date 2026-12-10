//! `pack doc mkdir <path>` — create a folder.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Mkdir {
    /// Absolute path of the folder
    pub path: String,
}

impl Op for Mkdir {
    type Output = Json<api::Entry>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::Mkdir {
            path: self.path.clone(),
        })?))
    }
}
