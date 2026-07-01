//! `pack write <path> <content>` — create or overwrite a document.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Write {
    /// Absolute pg-fs path, e.g. '/notes/idea.md'
    pub path: String,

    /// Full file contents (markdown is the convention)
    pub content: String,

    /// Tag set to apply after write (replaces existing tags)
    #[arg(long)]
    pub tags: Vec<String>,

    /// Permit overwriting an existing file
    #[arg(long)]
    pub overwrite: bool,
}

impl Op for Write {
    type Output = Json<fs::FsWriteOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let tags = if self.tags.is_empty() {
            None
        } else {
            Some(self.tags.clone())
        };
        let out = ctx.call_typed(
            method::FS_WRITE,
            &fs::FsWriteInput {
                path: self.path.clone(),
                content: self.content.clone(),
                tags,
                overwrite: self.overwrite,
            },
        )?;
        Ok(Json(out))
    }
}
