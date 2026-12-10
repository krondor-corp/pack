use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::{json, Value};
use uuid::Uuid;

use pack_api::workspace::{ListDocumentVersionsOutput, RestoreDocumentVersionOutput, VersionRow};

use crate::auth::User;
use crate::fs::{Document, DocumentVersion, FsError};
use crate::server::procedures::documents::{document_ref_schema, resolve_document};
use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::workspace::versions::{ListDocumentVersions, RestoreDocumentVersion};

#[async_trait]
impl Procedure for ListDocumentVersions {
    fn description() -> &'static str {
        "A document's saved versions, newest first, with each one's author, time and line count."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {
                "document": document_ref_schema("The document, by its id or its path.")
            },
            "required": ["document"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<ListDocumentVersionsOutput, ProcedureError> {
        let db = &ctx.state.database;
        let doc = resolve_document(ctx, &self.document).await?;

        let mut rows = DocumentVersion::list(db, doc.id())
            .await
            .map_err(|e| ProcedureError::Internal(e.to_string()))?;
        rows.sort_by_key(|row| std::cmp::Reverse(row.seq));

        let mut authors: HashMap<Uuid, String> = HashMap::new();
        for id in rows.iter().filter_map(|row| row.author_id) {
            if let std::collections::hash_map::Entry::Vacant(slot) = authors.entry(id) {
                if let Ok(Some(user)) = User::find_by_id(id, db).await {
                    slot.insert(user.name().to_string());
                }
            }
        }

        let line_counts: Vec<i32> = rows
            .iter()
            .map(|row| row.content_text.lines().count() as i32)
            .collect();
        let versions = rows
            .iter()
            .enumerate()
            .map(|(i, row)| VersionRow {
                id: row.id.to_string(),
                seq: row.seq,
                author: row
                    .author_id
                    .and_then(|id| authors.get(&id).cloned())
                    .unwrap_or_else(|| "—".to_string()),
                created_at: row.created_at.to_rfc3339(),
                line_count: line_counts[i] as u32,
                line_delta: line_counts[i] - line_counts.get(i + 1).copied().unwrap_or(0),
            })
            .collect();
        Ok(ListDocumentVersionsOutput { versions })
    }
}

#[async_trait]
impl Procedure for RestoreDocumentVersion {
    fn description() -> &'static str {
        "Make a past version the document's current content. History only grows: the restore \
         is saved as a new version. A locked document refuses it."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": { "version_id": { "type": "string" } },
            "required": ["version_id"],
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<RestoreDocumentVersionOutput, ProcedureError> {
        let db = &ctx.state.database;
        let version_id = Uuid::parse_str(&self.version_id).map_err(|_| {
            ProcedureError::InvalidParams(format!("invalid version id: {}", self.version_id))
        })?;
        let not_found = || FsError::NotFound(format!("version {version_id}"));

        // Someone else's version, or none, is the same `not found`.
        let target = DocumentVersion::load(db, version_id)
            .await
            .map_err(|_| not_found())?;
        let doc = match Document::by_id(db, target.fs_node_id).await {
            Ok(doc) if doc.user_id() == ctx.user.id() => doc,
            _ => return Err(not_found().into()),
        };
        if doc.is_locked() {
            return Err(FsError::Locked(doc.path().to_string()).into());
        }

        // Through the live room, so an open editor sees the restore and the
        // save records the new version.
        ctx.state
            .sync
            .set_text(
                doc.id(),
                ctx.user.id(),
                Some(ctx.user.id()),
                &target.content_text,
            )
            .await
            .map_err(|e| ProcedureError::Failed(e.to_string()))?;

        Ok(RestoreDocumentVersionOutput {
            id: doc.id().to_string(),
            path: doc.path().as_str().to_string(),
        })
    }
}
