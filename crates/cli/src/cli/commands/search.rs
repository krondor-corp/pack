//! `pack search <query>` — find documents, or with `--chunks` the passages
//! that match.

use clap::{Args, ValueEnum};
use pack_api::search;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

/// CLI mirror of `pack_api::search::TagMatch` (keeps clap out of pack-api).
#[derive(Copy, Clone, ValueEnum)]
pub enum MatchArg {
    All,
    Any,
}

impl From<MatchArg> for search::TagMatch {
    fn from(m: MatchArg) -> Self {
        match m {
            MatchArg::All => search::TagMatch::All,
            MatchArg::Any => search::TagMatch::Any,
        }
    }
}

#[derive(Args)]
pub struct Search {
    /// Free-text query
    pub query: String,

    /// Max hits (1–50)
    #[arg(long)]
    pub limit: Option<u32>,

    /// Restrict to documents carrying these tags
    #[arg(long)]
    pub tags: Vec<String>,

    /// How to combine tags
    #[arg(long = "match", value_enum)]
    pub match_mode: Option<MatchArg>,

    /// Return matching passages instead of documents
    #[arg(long)]
    pub chunks: bool,
}

impl Op for Search {
    type Output = Json<serde_json::Value>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let query = self.query.clone();
        let limit = self.limit;
        let tags = (!self.tags.is_empty()).then(|| self.tags.clone());
        let match_mode = self.match_mode.map(Into::into);

        let out = if self.chunks {
            serde_json::to_value(ctx.call_typed(&search::SearchChunks {
                query,
                limit,
                tags,
                match_mode,
            })?)
        } else {
            serde_json::to_value(ctx.call_typed(&search::SearchDocuments {
                query,
                limit,
                tags,
                match_mode,
            })?)
        };
        // Both outputs are plain data; serializing them cannot fail.
        Ok(Json(out.unwrap_or_default()))
    }
}
