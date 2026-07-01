//! `pack ls <path> [--tags …]` — list a directory, optionally filtering the
//! entries to those carrying at least one of the given tags.

use clap::Args;
use pack_api::{fs, method};

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Ls {
    /// Absolute pg-fs path, e.g. '/' or '/notes'
    pub path: String,

    /// Only show entries carrying at least one of these tags (case-insensitive)
    #[arg(long)]
    pub tags: Vec<String>,
}

impl Op for Ls {
    type Output = Json<fs::FsLsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let mut out: fs::FsLsOutput = ctx.call_typed(
            method::FS_LS,
            &fs::FsLsInput {
                path: self.path.clone(),
            },
        )?;

        if !self.tags.is_empty() {
            let wanted: Vec<String> = self.tags.iter().map(|t| t.to_lowercase()).collect();
            out.entries
                .retain(|e| e.tags.iter().any(|t| wanted.contains(&t.to_lowercase())));
        }

        Ok(Json(out))
    }
}
