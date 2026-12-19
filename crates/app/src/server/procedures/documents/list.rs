use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::documents::{ListDocumentsOutput, SortBy, SortDir};
use pack_api::search::TagMatch;

use super::summary;
use crate::fs::{DocumentSort, FsNode, ListDocumentsQuery};
use crate::server::procedures::{parse_path, Ctx, Procedure, ProcedureError};

const DEFAULT_LIMIT: u32 = 20;
const MAX_LIMIT: u32 = 100;

pub use pack_api::documents::list::ListDocuments;

#[async_trait]
impl Procedure for ListDocuments {
    fn description() -> &'static str {
        "List documents, one page at a time, with how many match in all. Optionally only those \
         under a folder (at any depth) or carrying certain tags, own or inherited from a folder. \
         Only documents are listed, never folders, and items carry no content: get a document \
         for that."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Only documents under this folder, at any depth. Omit for every document." },
                "tags": { "type": "array", "items": { "type": "string" }, "description": "Only documents carrying these tags." },
                "match": { "type": "string", "enum": ["all", "any"], "default": "any", "description": "`any` = at least one of the tags; `all` = every tag." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 },
                "cursor": { "type": "string", "description": "`next_cursor` from the previous page. Omit for the first page." },
                "sort_by": { "type": "string", "enum": ["path", "updated_at", "created_at"], "default": "path" },
                "sort_dir": { "type": "string", "enum": ["asc", "desc"], "default": "asc" }
            },
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ListDocumentsOutput, ProcedureError> {
        let under = self.path.as_deref().map(parse_path).transpose()?;
        let tags: Vec<String> = self
            .tags
            .unwrap_or_default()
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        let limit = self.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT) as i64;
        let offset = match self.cursor.as_deref() {
            None => 0,
            Some(cursor) => cursor
                .parse::<i64>()
                .ok()
                .filter(|n| *n >= 0)
                .ok_or_else(|| ProcedureError::InvalidParams("invalid cursor".into()))?,
        };

        let (rows, total) = FsNode::list_documents(
            &ctx.state.database,
            ctx.user.id(),
            &ListDocumentsQuery {
                under: under.as_ref(),
                name_suffix: None,
                tags: &tags,
                match_all: self.match_mode == Some(TagMatch::All),
                sort_by: match self.sort_by.unwrap_or(SortBy::Path) {
                    SortBy::Path => DocumentSort::Path,
                    SortBy::UpdatedAt => DocumentSort::UpdatedAt,
                    SortBy::CreatedAt => DocumentSort::CreatedAt,
                },
                descending: self.sort_dir == Some(SortDir::Desc),
                limit,
                offset,
            },
        )
        .await?;

        let next = offset + rows.len() as i64;
        Ok(ListDocumentsOutput {
            items: rows.iter().map(summary).collect(),
            total: total as u64,
            next_cursor: (next < total).then(|| next.to_string()),
        })
    }
}
