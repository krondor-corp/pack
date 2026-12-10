//! `pack doc list` — list documents, one page at a time.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};
use pack_api::search::TagMatch;

#[derive(Args)]
pub struct List {
    /// Only documents under this folder, at any depth
    #[arg(long)]
    pub path: Option<String>,

    /// Only documents carrying these tags
    #[arg(long)]
    pub tags: Vec<String>,

    /// Require every tag instead of any
    #[arg(long)]
    pub all: bool,

    /// Page size (1–100)
    #[arg(long)]
    pub limit: Option<u32>,

    /// `next_cursor` from the previous page
    #[arg(long)]
    pub cursor: Option<String>,

    /// Sort by last update, newest first, instead of by path
    #[arg(long)]
    pub recent: bool,
}

impl Op for List {
    type Output = Json<api::ListDocumentsOutput>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::ListDocuments {
            path: self.path.clone(),
            tags: (!self.tags.is_empty()).then(|| self.tags.clone()),
            match_mode: self.all.then_some(TagMatch::All),
            limit: self.limit,
            cursor: self.cursor.clone(),
            sort_by: self.recent.then_some(api::SortBy::UpdatedAt),
            sort_dir: self.recent.then_some(api::SortDir::Desc),
        })?))
    }
}
