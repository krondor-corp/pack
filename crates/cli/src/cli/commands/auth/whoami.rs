//! `pack auth whoami` — print the authenticated caller's identity.

use clap::Args;
use pack_api::auth;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Whoami {}

impl Op for Whoami {
    type Output = Json<auth::WhoAmIOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(&auth::WhoAmI {})?;
        Ok(Json(out))
    }
}
