//! `pack list-tags` — list tag definitions.

use clap::Args;
use pack_api::{method, tags};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct ListTags {
    /// Include archived tags
    #[arg(long)]
    pub include_archived: bool,

    /// Case-insensitive name prefix filter
    #[arg(long)]
    pub prefix: Option<String>,
}

impl Op for ListTags {
    type Output = Json<tags::ListTagsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::LIST_TAGS,
            &tags::ListTagsInput {
                include_archived: self.include_archived,
                prefix: self.prefix.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
