//! `pack edit <path> --old <s> --new <s>` — replace a unique substring.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Edit {
    /// Absolute pg-fs path of the document to edit
    pub path: String,

    /// Substring to find — must be unique in the file
    #[arg(long)]
    pub old: String,

    /// Replacement (empty string deletes `old`)
    #[arg(long, default_value = "")]
    pub new: String,
}

impl Op for Edit {
    type Output = Json<fs::FsEditOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let out = ctx.call_typed(
            method::FS_EDIT,
            &fs::FsEditInput {
                path: self.path.clone(),
                old_str: self.old.clone(),
                new_str: self.new.clone(),
            },
        )?;
        Ok(Json(out))
    }
}
