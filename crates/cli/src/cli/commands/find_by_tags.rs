//! `pack find-by-tags <tag>...` — documents whose tags overlap ANY given tag.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct FindByTags {
    /// One or more canonical tags (match = ANY overlap)
    #[arg(required = true)]
    pub tags: Vec<String>,
}

impl Op for FindByTags {
    type Output = Json<fs::FsFindByTagsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::FS_FIND_BY_TAGS,
            &fs::FsFindByTagsInput {
                tags: self.tags.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
