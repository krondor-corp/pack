//! pg-fs traversal and authoring procedures.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::fs::*;
use pack_core::database::models::{
    DocumentVersion, FsError, FsNode, LsOptions, ResolveState, RmOptions,
};
use pack_core::database::types::FsPath;

use super::{schema_of, Ctx, Procedure, ProcedureError};

/// Cap on `fs_cat` content to keep responses bounded.
const MAX_CAT_BYTES: usize = 256 * 1024;

fn parse_path(raw: &str) -> Result<FsPath, ProcedureError> {
    FsPath::new(raw).map_err(|e| ProcedureError::InvalidParams(format!("invalid path: {e}")))
}

/// Map a pg-fs error to a soft (`isError`/`-32000`) procedure failure.
fn fs_failed(e: FsError) -> ProcedureError {
    let msg = match e {
        FsError::NotFound(m) => format!("not found: {m}"),
        FsError::NotADocument(m) => format!("not a document: {m}"),
        FsError::NotAFolder(m) => format!("not a folder: {m}"),
        FsError::NotEmpty(m) => format!("not empty: {m}"),
        FsError::AlreadyExists(m) => format!("already exists: {m}"),
        FsError::InvalidPath(m) => format!("invalid path: {m}"),
        other => format!("fs error: {other}"),
    };
    ProcedureError::Failed(msg)
}

fn node_summary(n: &FsNode) -> NodeSummary {
    NodeSummary {
        path: n.path().as_str().to_string(),
        kind: n.node_type().as_str().to_string(),
        size_bytes: n.content().map(|c| c.len() as u64),
        tags: n.tags().to_vec(),
        updated_at: n.updated_at().to_rfc3339(),
    }
}

// ---------- fs_ls ----------

pub struct FsLs;

#[async_trait]
impl Procedure for FsLs {
    type Input = FsLsInput;
    type Output = FsLsOutput;

    fn name(&self) -> &'static str {
        "fs_ls"
    }

    fn description(&self) -> &'static str {
        "List the immediate children of a directory in the document filesystem. \
         Returns each entry's path, kind (document|folder), size in bytes (for documents), \
         tags, and last-updated timestamp."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/' or '/notes'." }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsLsOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsLsInput) -> Result<FsLsOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        let opts = LsOptions {
            deep: false,
            ..Default::default()
        };
        let children = FsNode::ls(&ctx.state.database, &path, &opts, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        let entries = children.iter().map(node_summary).collect();
        Ok(FsLsOutput {
            path: path.as_str().to_string(),
            entries,
        })
    }
}

// ---------- fs_cat ----------

pub struct FsCat;

#[async_trait]
impl Procedure for FsCat {
    type Input = FsCatInput;
    type Output = FsCatOutput;

    fn name(&self) -> &'static str {
        "fs_cat"
    }

    fn description(&self) -> &'static str {
        "Read a document by its pg-fs path. Returns the file's text content (capped at 256 KiB) \
         and metadata."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsCatOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsCatInput) -> Result<FsCatOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        let node = FsNode::cat(&ctx.state.database, &path, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        let full = node.content().unwrap_or("");
        let truncated = full.len() > MAX_CAT_BYTES;
        let content = if truncated {
            // Back off to a char boundary — a fixed byte slice panics when the
            // cap lands inside a multi-byte character.
            let mut cut = MAX_CAT_BYTES;
            while !full.is_char_boundary(cut) {
                cut -= 1;
            }
            &full[..cut]
        } else {
            full
        };
        Ok(FsCatOutput {
            path: node.path().as_str().to_string(),
            kind: node.node_type().as_str().to_string(),
            content: content.to_string(),
            size_bytes: full.len() as u64,
            truncated,
            tags: node.tags().to_vec(),
            updated_at: node.updated_at().to_rfc3339(),
        })
    }
}

// ---------- fs_stat ----------

pub struct FsStat;

#[async_trait]
impl Procedure for FsStat {
    type Input = FsStatInput;
    type Output = FsStatOutput;

    fn name(&self) -> &'static str {
        "fs_stat"
    }

    fn description(&self) -> &'static str {
        "Return metadata for a path without reading content: kind, size, tags, and timestamps."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsStatOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsStatInput) -> Result<FsStatOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        let stat = FsNode::stat(&ctx.state.database, &path, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        Ok(FsStatOutput {
            path: stat.path.as_str().to_string(),
            kind: stat.node_type.as_str().to_string(),
            size_bytes: stat.size.map(|s| s as u64),
            tags: stat.tags,
            effective_tags: stat.effective_tags,
            created_at: stat.created_at.to_rfc3339(),
            updated_at: stat.updated_at.to_rfc3339(),
        })
    }
}

// ---------- fs_find_by_tags ----------

pub struct FsFindByTags;

#[async_trait]
impl Procedure for FsFindByTags {
    type Input = FsFindByTagsInput;
    type Output = FsFindByTagsOutput;

    fn name(&self) -> &'static str {
        "fs_find_by_tags"
    }

    fn description(&self) -> &'static str {
        "List documents whose tag set overlaps ANY of the given tags. Tags must be canonical \
         (e.g. 'email', 'user:<uuid>'). Returns matching paths with their full tag sets."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "tags": { "type": "array", "items": { "type": "string" }, "minItems": 1 }
            },
            "required": ["tags"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsFindByTagsOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: FsFindByTagsInput,
    ) -> Result<FsFindByTagsOutput, ProcedureError> {
        if input.tags.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "tags must be non-empty".into(),
            ));
        }
        let borrowed: Vec<&str> = input.tags.iter().map(String::as_str).collect();
        let nodes = FsNode::find_by_tags(&ctx.state.database, &borrowed, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        let entries = nodes.iter().map(node_summary).collect();
        Ok(FsFindByTagsOutput {
            tags: input.tags,
            entries,
        })
    }
}

// ---------- fs_write ----------

pub struct FsWrite;

#[async_trait]
impl Procedure for FsWrite {
    type Input = FsWriteInput;
    type Output = FsWriteOutput;

    fn name(&self) -> &'static str {
        "fs_write"
    }

    fn description(&self) -> &'static str {
        "Create or overwrite a document at the given pg-fs path. The file is queued for \
         re-chunking + embedding, so it becomes searchable shortly after the call returns. \
         Optional `tags` replaces the document's tag set in the same call. \
         Refuses to clobber an existing file unless `overwrite: true` — set this explicitly \
         when revising or replacing prior content."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path, e.g. '/notes/idea.md'." },
                "content": { "type": "string", "description": "Full file contents. Markdown is the convention." },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Optional tag set to apply after write. Replaces (does not append to) any existing tags. Friendly names are accepted case-insensitively."
                },
                "overwrite": {
                    "type": "boolean",
                    "default": false,
                    "description": "Permit overwriting an existing file. Defaults to false to guard against accidental clobbers."
                }
            },
            "required": ["path", "content"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsWriteOutput>())
    }

    async fn run(
        &self,
        ctx: &Ctx<'_>,
        input: FsWriteInput,
    ) -> Result<FsWriteOutput, ProcedureError> {
        let state = ctx.state;
        let path = parse_path(&input.path)?;

        if !input.overwrite {
            // Resolve to detect an existing document. Folders / virtual paths
            // can't be overwritten by `write` anyway — let `FsNode::write`
            // surface those errors so we don't duplicate its logic.
            match FsNode::resolve(&state.database, &path, ctx.user.id()).await {
                Ok(res) if matches!(res.state, ResolveState::Document) => {
                    return Err(ProcedureError::Failed(format!(
                        "refusing to overwrite existing document at {path} — pass `overwrite: true` to replace"
                    )));
                }
                Ok(_) => {}
                Err(e) => return Err(fs_failed(e)),
            }
        }

        let body = if input.content.is_empty() {
            None
        } else {
            Some(input.content.as_str())
        };
        let node = FsNode::write(&state.database, &path, body, ctx.user.id())
            .await
            .map_err(fs_failed)?;

        // Queue indexing before touching tags — a tag failure must not strand
        // the file without chunks/embeddings.
        state.tasks.enqueue_chunk_embed(node.id());

        // API-key write-stamp (Ctx::stamp_tags): explicit `tags` replace the
        // set; with none given, the document's current tags are preserved and
        // the key's tags merged in. `tag_names` is a junction-only read — the
        // write's RETURNING row is base-table and carries no tags, and there's
        // no reason to re-read content we just wrote.
        let tags = if input.tags.is_none() && !ctx.has_stamp() {
            // No tag changes — report the document's real (surviving) tags.
            FsNode::tag_names(&state.database, node.id())
                .await
                .map_err(fs_failed)?
        } else {
            let base = match input.tags {
                Some(v) => v,
                None => FsNode::tag_names(&state.database, node.id())
                    .await
                    .map_err(fs_failed)?,
            };
            let names = ctx.stamp_tags(base);
            FsNode::set_tags(&state.database, node.id(), &names, ctx.user.id())
                .await
                .map_err(|e| {
                    // Write + indexing already succeeded; surface the tag failure
                    // but don't lose the path.
                    ProcedureError::Failed(format!("wrote {path} but failed to apply tags: {e}"))
                })?
                .tags()
                .to_vec()
        };

        Ok(FsWriteOutput {
            path: node.path().as_str().to_string(),
            node_id: node.id().to_string(),
            size_bytes: node.content().map(|c| c.len()).unwrap_or(0) as u64,
            tags,
            indexing: "queued".to_string(),
        })
    }
}

// ---------- fs_edit ----------

pub struct FsEdit;

#[async_trait]
impl Procedure for FsEdit {
    type Input = FsEditInput;
    type Output = FsEditOutput;

    fn name(&self) -> &'static str {
        "fs_edit"
    }

    fn description(&self) -> &'static str {
        "Make a targeted edit to an existing document by replacing a unique substring. \
         `old_str` must appear EXACTLY ONCE in the file — include enough surrounding context \
         (whitespace, neighbouring lines) to disambiguate. \
         The edit is recorded as a new `document_version` so history is preserved, the live \
         CRDT room (if any editor session is open) is synchronised, and the document is \
         re-queued for embedding. Use this for surgical updates instead of rewriting the file \
         with `fs_write`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path of the document to edit." },
                "old_str": { "type": "string", "description": "Substring to find. Must be unique in the file." },
                "new_str": { "type": "string", "description": "Replacement. Empty string deletes `old_str`." }
            },
            "required": ["path", "old_str", "new_str"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsEditOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsEditInput) -> Result<FsEditOutput, ProcedureError> {
        let state = ctx.state;
        let path = parse_path(&input.path)?;
        let (old_str, new_str) = (input.old_str.as_str(), input.new_str.as_str());

        if old_str.is_empty() {
            return Err(ProcedureError::InvalidParams(
                "`old_str` must be non-empty".into(),
            ));
        }
        if old_str == new_str {
            return Err(ProcedureError::InvalidParams(
                "`old_str` and `new_str` are identical — no edit to apply".into(),
            ));
        }

        let node = FsNode::cat(&state.database, &path, ctx.user.id())
            .await
            .map_err(fs_failed)?;
        let original = node.content().unwrap_or("");

        match original.matches(old_str).count() {
            0 => {
                return Err(ProcedureError::Failed(format!(
                    "`old_str` not found in {path} — verify the exact text (whitespace, casing, line endings)"
                )));
            }
            1 => {}
            n => {
                return Err(ProcedureError::Failed(format!(
                    "`old_str` matches {n} places in {path} — add surrounding context to make it unique"
                )));
            }
        }

        let new_content = original.replacen(old_str, new_str, 1);
        let node_id = node.id();

        // Sync the CRDT room (if anyone has the doc open) and grab the update
        // bytes for the version row. Mirrors the restore.rs pattern.
        let update_bytes = state.sync.swap_text(node_id, &new_content);

        if let Err(e) = DocumentVersion::create(
            &state.database,
            node_id,
            update_bytes,
            new_content.clone(),
            None,
        )
        .await
        {
            // Don't abort the write — the version log is best-effort, same as
            // the sync-loop's behaviour when DocumentVersion::create fails.
            tracing::error!(node_id = %node_id, error = %e, "fs_edit: document_version write failed");
        }

        let body = if new_content.is_empty() {
            None
        } else {
            Some(new_content.as_str())
        };
        FsNode::write(&state.database, &path, body, ctx.user.id())
            .await
            .map_err(fs_failed)?;

        state.tasks.enqueue_chunk_embed(node_id);

        // An edit is a write — it carries the API-key stamp like fs_write and
        // set_tags do, so a scoped agent's edits stay labeled.
        if ctx.has_stamp() {
            let current = FsNode::tag_names(&state.database, node_id)
                .await
                .map_err(fs_failed)?;
            let names = ctx.stamp_tags(current);
            FsNode::set_tags(&state.database, node_id, &names, ctx.user.id())
                .await
                .map_err(|e| {
                    ProcedureError::Failed(format!("edited {path} but failed to apply tags: {e}"))
                })?;
        }

        Ok(FsEditOutput {
            path: path.as_str().to_string(),
            node_id: node_id.to_string(),
            old_size_bytes: original.len() as u64,
            new_size_bytes: new_content.len() as u64,
            indexing: "queued".to_string(),
        })
    }
}

// ---------- fs_rm ----------

pub struct FsRm;

#[async_trait]
impl Procedure for FsRm {
    type Input = FsRmInput;
    type Output = FsRmOutput;

    fn name(&self) -> &'static str {
        "fs_rm"
    }

    fn description(&self) -> &'static str {
        "Delete a document at the given pg-fs path. The fs_node row is removed, but its \
         chunks are soft-archived so the search trail remains recoverable. \
         Refuses to remove non-empty folders unless `recursive: true`."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Absolute pg-fs path to remove." },
                "recursive": {
                    "type": "boolean",
                    "default": false,
                    "description": "Required to remove a folder that has children."
                }
            },
            "required": ["path"],
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<FsRmOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, input: FsRmInput) -> Result<FsRmOutput, ProcedureError> {
        let path = parse_path(&input.path)?;
        FsNode::rm(
            &ctx.state.database,
            &path,
            &RmOptions {
                recursive: input.recursive,
            },
            ctx.user.id(),
        )
        .await
        .map_err(fs_failed)?;
        Ok(FsRmOutput {
            path: path.as_str().to_string(),
            removed: true,
            chunks: "archived".to_string(),
        })
    }
}
