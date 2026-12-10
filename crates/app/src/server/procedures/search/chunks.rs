//! `search_chunks`: hybrid (lexical + semantic) search ranking passages.

use async_trait::async_trait;
use serde_json::Value;

use pack_api::search::{ChunkHit, SearchChunksOutput};

use super::{documents_with_tags, prepare, sanitize};
use crate::fs::search::search_chunks;
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::search::chunks::SearchChunks;

#[async_trait]
impl Procedure for SearchChunks {
    fn description() -> &'static str {
        "Search documents for the passages that answer a question: by what they say, related \
         meaning, or words in their path, best match first. Each hit is one passage with its \
         text, the document it is in and its heading path, and a score in (0, 1]. Use this to \
         retrieve information; use `search_documents` to find a document. Optionally only \
         documents carrying certain tags. Text written in the last minute may not be found yet."
    }

    fn input_schema() -> Value {
        super::input_schema()
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<SearchChunksOutput, ProcedureError> {
        let state = ctx.state;
        let prepared = prepare(ctx, self.tags, self.match_mode, self.limit).await?;

        let mut hits = search_chunks(
            &state.database,
            &state.ai,
            &self.query,
            Some(prepared.fetch),
            ctx.user.id(),
        )
        .await
        .map_err(sanitize)?;

        if let Some(wanted) = prepared.tags.as_deref() {
            let ids: Vec<uuid::Uuid> = hits.iter().map(|h| h.fs_node_id).collect();
            let allowed =
                documents_with_tags(&state.database, &ids, wanted, prepared.match_mode).await?;
            hits.retain(|h| allowed.contains(&h.fs_node_id));
        }

        Ok(SearchChunksOutput {
            query: self.query,
            tags: prepared.tags,
            match_mode: prepared.match_mode.as_str().to_string(),
            hits: hits
                .into_iter()
                .take(prepared.limit)
                .map(|h| ChunkHit {
                    document_id: h.fs_node_id.to_string(),
                    path: h.path,
                    heading_path: h.heading_path,
                    content: h.content,
                    score: h.score,
                })
                .collect(),
        })
    }
}
