//! `search_documents`: hybrid (lexical + semantic) search ranking documents.

use async_trait::async_trait;
use serde_json::Value;

use pack_api::search::{DocumentHit, SearchDocumentsOutput};

use super::{documents_with_tags, prepare, sanitize};
use crate::fs::search::search_documents;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::search::documents::SearchDocuments;

#[async_trait]
impl Procedure for SearchDocuments {
    fn description() -> &'static str {
        "Find documents by what they say, related meaning, or words in their path, best match \
         first. Each hit is one document with its id, path, a score in (0, 1], and its \
         best-matching passage as a snippet; get the document for its full content. Use this \
         when you don't know which document holds something; use `search_chunks` for the \
         passages themselves, and `ls` to look around the tree. Optionally only documents \
         carrying certain tags."
    }

    fn input_schema() -> Value {
        super::input_schema()
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<SearchDocumentsOutput, ProcedureError> {
        let state = ctx.state;
        let prepared = prepare(ctx, self.tags, self.match_mode, self.limit).await?;

        let mut hits = search_documents(
            &state.database,
            &state.ai,
            &self.query,
            Some(prepared.fetch),
            ctx.user.id(),
        )
        .await
        .map_err(sanitize)?;

        if let Some(wanted) = prepared.tags.as_deref() {
            let ids: Vec<uuid::Uuid> = hits.iter().map(|h| h.id).collect();
            let allowed =
                documents_with_tags(&state.database, &ids, wanted, prepared.match_mode).await?;
            hits.retain(|h| allowed.contains(&h.id));
        }

        Ok(SearchDocumentsOutput {
            query: self.query,
            tags: prepared.tags,
            match_mode: prepared.match_mode.as_str().to_string(),
            hits: hits
                .into_iter()
                .take(prepared.limit)
                .map(|h| DocumentHit {
                    id: h.id.to_string(),
                    path: h.path,
                    score: h.score as f32,
                    heading_path: h.heading_path,
                    snippet: h.snippet,
                })
                .collect(),
        })
    }
}
