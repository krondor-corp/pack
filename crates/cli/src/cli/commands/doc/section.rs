//! `pack doc section <document> --heading <h> [content]` — rewrite or delete a section.

use clap::Args;
use pack_api::documents as api;

use crate::cli::ctx::{Ctx, RpcError};
use crate::cli::op::{Json, Op};

#[derive(Args)]
pub struct Section {
    /// The document: its path (e.g. '/notes/idea.md') or its id
    pub document: String,

    /// The new body under the heading; the section is deleted when omitted
    pub content: Option<String>,

    /// The section's heading; repeat for a nested heading, outermost first
    #[arg(long, required = true)]
    pub heading: Vec<String>,
}

impl Op for Section {
    type Output = Json<api::ContentChange>;
    type Error = RpcError;

    fn run(&self, ctx: &Ctx) -> Result<Self::Output, RpcError> {
        Ok(Json(ctx.call_typed(&api::ReplaceDocumentSection {
            document: api::DocumentRef::parse(&self.document),
            heading: self.heading.clone(),
            content: self.content.clone(),
        })?))
    }
}
