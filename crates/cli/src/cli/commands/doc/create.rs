//! `pack doc create <path> [content]` — create a document. A taken path is refused.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Create {
    /// Absolute path, e.g. '/notes/idea.md'
    pub path: String,

    /// The document's content (markdown); empty when omitted
    pub content: Option<String>,

    /// Tags to apply
    #[arg(long)]
    pub tags: Vec<String>,
}

impl Op for Create {
    type Output = Json<api::DocumentSummary>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::CreateDocument {
            path: self.path.clone(),
            content: self.content.clone(),
            tags: (!self.tags.is_empty()).then(|| self.tags.clone()),
        })?))
    }
}
