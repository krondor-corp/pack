//! `pack search <query>` — semantic search over indexed documents.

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
}

impl Op for Search {
    type Output = Json<search::SearchOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let tags = if self.tags.is_empty() {
            None
        } else {
            Some(self.tags.clone())
        };
        let out = ctx.call_typed(
            pack_api::search::documents::NAME,
            &search::SearchDocuments {
                query: self.query.clone(),
                limit: self.limit,
                tags,
                match_mode: self.match_mode.map(Into::into),
            },
        )?;
        Ok(Json(out))
    }
}
