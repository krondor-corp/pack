//! `pack ping` — health check + identity. The reference typed command: builds
//! a `pack_api` Input, calls `call_typed`, gets a typed Output back.

use clap::Args;
use pack_api::ping;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Ping {}

impl Op for Ping {
    type Output = Json<ping::PingOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(pack_api::ping::NAME, &ping::PingInput {})?;
        Ok(Json(out))
    }
}
