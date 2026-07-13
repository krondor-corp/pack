//! `pack tags list` — list tag definitions.

use clap::Args;
use pack_api::tags;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct List {
    /// Include archived tags
    #[arg(long)]
    pub include_archived: bool,

    /// Case-insensitive name prefix filter
    #[arg(long)]
    pub prefix: Option<String>,
}

impl Op for List {
    type Output = Json<tags::ListTagsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(&tags::ListTags {
            include_archived: self.include_archived,
            prefix: self.prefix.clone(),
        })?;
        Ok(Json(out))
    }
}
