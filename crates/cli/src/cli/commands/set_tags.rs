//! `pack set-tags <path> <tag>...` — replace a document's tag set.

use clap::Args;
use pack_api::{method, tags};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct SetTags {
    /// Absolute pg-fs path of the document
    pub path: String,

    /// Full replacement tag set (omit all to clear)
    pub tags: Vec<String>,
}

impl Op for SetTags {
    type Output = Json<tags::SetTagsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::SET_TAGS,
            &tags::SetTagsInput {
                path: self.path.clone(),
                tags: self.tags.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
