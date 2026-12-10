//! `pack doc insert <document> <content>` — add text at the end, the start, or below a heading.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Insert {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The markdown to insert
    pub content: String,

    /// Insert at the start instead of the end
    #[arg(long, conflicts_with = "heading")]
    pub start: bool,

    /// Insert directly below this heading; repeat for a nested heading,
    /// outermost first
    #[arg(long)]
    pub heading: Vec<String>,
}

impl Op for Insert {
    type Output = Json<api::ContentChange>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        let position = if self.start {
            api::InsertPosition::Start
        } else if self.heading.is_empty() {
            api::InsertPosition::End
        } else {
            api::InsertPosition::AfterHeading
        };
        Ok(Json(ctx.call_typed(&api::InsertDocumentContent {
            document: api::DocumentRef::parse(&self.document),
            content: self.content.clone(),
            position,
            heading: (!self.heading.is_empty()).then(|| self.heading.clone()),
        })?))
    }
}
