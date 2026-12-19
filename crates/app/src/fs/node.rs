use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::fs::document::DocumentChunk;
use crate::fs::tags::Tag;
use crate::fs::FsPath;

#[derive(Debug, thiserror::Error)]
pub enum FsError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("already exists: {0}")]
    AlreadyExists(String),
    #[error("not a document: {0}")]
    NotADocument(String),
    #[error("not a folder: {0}")]
    NotAFolder(String),
    #[error("not empty: {0}")]
    NotEmpty(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("locked: {0} — unlock it before editing or deleting")]
    Locked(String),
    #[error("unknown tag: {0:?} — tags must be registered in tag_definition before use")]
    UnknownTag(String),
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FsNodeType {
    Document,
    Folder,
}

impl FsNodeType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Folder => "folder",
        }
    }
}

impl std::fmt::Display for FsNodeType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for FsNodeType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "document" => Ok(Self::Document),
            "folder" => Ok(Self::Folder),
            other => Err(format!("invalid node type: {other}")),
        }
    }
}

/// A filesystem node — either a document or folder. Owned by a user; every
/// read/write is scoped to `user_id`.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct FsNode {
    id: Uuid,
    user_id: Uuid,
    /// The containing folder; `None` at the top level.
    parent_id: Option<Uuid>,
    /// Derived by trigger from the parent's path and `name`; never written.
    path: FsPath,
    #[sqlx(rename = "type")]
    node_type: String,
    content: Option<String>,
    // Sourced from the `fs_node_with_tags` view (aggregated from the
    // `fs_node_tag` junction). `default` so base-table `RETURNING *` writes,
    // which don't select a `tags` column, deserialize fine (empty until read
    // back through the view).
    #[sqlx(default)]
    tags: Vec<String>,
    // Own tags PLUS every ancestor folder's tags (folder tags are inherited).
    // From the view; `default` so base-table writes deserialize (empty until
    // read back through the view).
    #[sqlx(default)]
    effective_tags: Vec<String>,
    locked_at: Option<DateTime<Utc>>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

// --- Accessors ---

impl FsNode {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    pub fn parent_id(&self) -> Option<Uuid> {
        self.parent_id
    }

    pub fn archived_at(&self) -> Option<&DateTime<Utc>> {
        self.archived_at.as_ref()
    }

    pub fn path(&self) -> &FsPath {
        &self.path
    }

    pub fn node_type(&self) -> FsNodeType {
        self.node_type.parse().unwrap_or(FsNodeType::Document)
    }

    pub fn content(&self) -> Option<&str> {
        self.content.as_deref()
    }

    /// The node's own (directly-assigned) tags — what the tag editor edits.
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    /// Own tags plus tags inherited from ancestor folders.
    pub fn effective_tags(&self) -> &[String] {
        &self.effective_tags
    }

    /// When the document was locked against edits; `None` = editable.
    pub fn locked_at(&self) -> Option<&DateTime<Utc>> {
        self.locked_at.as_ref()
    }

    pub fn is_locked(&self) -> bool {
        self.locked_at.is_some()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }

    pub fn is_document(&self) -> bool {
        self.node_type() == FsNodeType::Document
    }

    pub fn is_folder(&self) -> bool {
        self.node_type() == FsNodeType::Folder
    }

    pub fn name(&self) -> &str {
        self.path.name()
    }
}

// --- Operations ---
//
// Every path-based method takes a `user_id: Uuid` — all state is scoped to
// the calling user's pack. Cross-user access by path or by id returns
// `NotFound` to hide existence (see T-064).
//
// A node is stored as (parent_id, name); `path` is derived by trigger. Every
// folder on a live path is a real row, and removed nodes are archived, not
// deleted. Readers go through `fs_node_with_tags`, which shows live rows only.

/// Escape LIKE metacharacters in a path before embedding it in a pattern.
/// Without this, `_`/`%` in a folder name act as wildcards — `ls /my_notes`
/// would leak `/my-notes/*` children.
fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Turn a tree trigger or uniqueness failure into a typed error. The trigger
/// (`fs_node_derive_path`) raises its own SQLSTATEs; see the migration.
fn tree_error(e: sqlx::Error, path: &FsPath) -> FsError {
    let code = e
        .as_database_error()
        .and_then(|d| d.code())
        .map(|c| c.into_owned());
    match code.as_deref() {
        Some("PF001") => FsError::InvalidPath(format!("invalid name: {path}")),
        Some("PF002") | Some("PF004") => {
            FsError::NotFound(format!("parent folder of {path} no longer exists"))
        }
        Some("PF003") => FsError::NotAFolder(format!("parent of {path}")),
        Some("PF005") => FsError::InvalidPath("cannot move into a subdirectory of itself".into()),
        Some("23505") => FsError::AlreadyExists(path.to_string()),
        _ => FsError::Db(e),
    }
}

impl FsNode {
    /// Resolve the state of a path within a user's pack. The root resolves
    /// as a folder with no node: it has no row.
    pub async fn resolve(
        db: &Database,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<ResolveResult, FsError> {
        Self::resolve_with(&**db, path, user_id).await
    }

    /// Write (upsert) a document in the user's pack, creating any missing
    /// parent folders.
    pub async fn write(
        db: &Database,
        path: &FsPath,
        content: Option<&str>,
        user_id: Uuid,
    ) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot write to root".into()));
        }
        let mut tx = db.begin().await?;

        let parent_id = match path.parent() {
            Some(parent) => Self::ensure_folder(&mut tx, &parent, user_id).await?,
            None => None,
        };

        // One statement creates or overwrites, so two concurrent writes to a
        // new path cannot both insert. It declines (returns no row) when the
        // live node at this path is a folder or a locked document.
        let written = sqlx::query_as::<_, FsNode>(
            "INSERT INTO fs_node (user_id, parent_id, name, type, content) \
             VALUES ($1, $2, $3, 'document', $4) \
             ON CONFLICT (user_id, parent_id, name) WHERE archived_at IS NULL \
             DO UPDATE SET content = EXCLUDED.content \
                 WHERE fs_node.type = 'document' AND fs_node.locked_at IS NULL \
             RETURNING *",
        )
        .bind(user_id)
        .bind(parent_id)
        .bind(path.name())
        .bind(content)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| tree_error(e, path))?;

        let node = match written {
            Some(node) => node,
            None => {
                let existing = Self::resolve_with(&mut *tx, path, user_id).await?;
                return Err(match existing.node {
                    Some(n) if n.is_folder() => FsError::NotADocument(path.to_string()),
                    Some(_) => FsError::Locked(path.to_string()),
                    None => FsError::InvalidPath(format!("cannot write to {path}")),
                });
            }
        };

        tx.commit().await?;

        Ok(node)
    }

    /// A live node of the user's by id. `None` when there is none, or it is
    /// someone else's.
    pub async fn by_id(db: &Database, id: Uuid, user_id: Uuid) -> Result<Option<FsNode>, FsError> {
        Ok(sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await?)
    }

    /// Create a document, and any missing folders above it. Unlike
    /// [`Self::write`] this never overwrites: a path that is taken, by a
    /// document or a folder, is `AlreadyExists`.
    pub async fn create_document(
        db: &Database,
        path: &FsPath,
        content: Option<&str>,
        user_id: Uuid,
    ) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath(
                "cannot create a document at root".into(),
            ));
        }
        let mut tx = db.begin().await?;

        let parent_id = match path.parent() {
            Some(parent) => Self::ensure_folder(&mut tx, &parent, user_id).await?,
            None => None,
        };

        let node = sqlx::query_as::<_, FsNode>(
            "INSERT INTO fs_node (user_id, parent_id, name, type, content) \
             VALUES ($1, $2, $3, 'document', $4) RETURNING *",
        )
        .bind(user_id)
        .bind(parent_id)
        .bind(path.name())
        .bind(content)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| tree_error(e, path))?;

        tx.commit().await?;

        Ok(node)
    }

    /// One page of the user's documents (never folders), with how many match
    /// in all. `under` limits it to a folder's subtree; `tags` to documents
    /// whose effective tags overlap (or, with `match_all`, contain) them.
    pub async fn list_documents(
        db: &Database,
        user_id: Uuid,
        query: &ListDocumentsQuery<'_>,
    ) -> Result<(Vec<FsNode>, i64), FsError> {
        let prefix = match query.under {
            Some(folder) if folder.as_str() != "/" => {
                Some(format!("{}/%", escape_like(folder.as_str())))
            }
            _ => None,
        };
        // Column and direction come from enums, never from caller text.
        let order = match (query.sort_by, query.descending) {
            (DocumentSort::Path, false) => "path COLLATE \"C\" ASC",
            (DocumentSort::Path, true) => "path COLLATE \"C\" DESC",
            (DocumentSort::UpdatedAt, false) => "updated_at ASC, id ASC",
            (DocumentSort::UpdatedAt, true) => "updated_at DESC, id DESC",
            (DocumentSort::CreatedAt, false) => "created_at ASC, id ASC",
            (DocumentSort::CreatedAt, true) => "created_at DESC, id DESC",
        };
        const FILTER: &str = "user_id = $1 AND type = 'document' \
             AND ($2::text IS NULL OR path LIKE $2) \
             AND (cardinality($3::text[]) = 0 \
                  OR (CASE WHEN $4 THEN effective_tags @> $3 ELSE effective_tags && $3 END)) \
             AND ($5::text IS NULL OR name LIKE $5)";

        let suffix = query
            .name_suffix
            .map(|suffix| format!("%{}", escape_like(suffix)));

        let total: i64 = sqlx::query_scalar(&format!(
            "SELECT COUNT(*) FROM fs_node_with_tags WHERE {FILTER}"
        ))
        .bind(user_id)
        .bind(&prefix)
        .bind(query.tags)
        .bind(query.match_all)
        .bind(&suffix)
        .fetch_one(&**db)
        .await?;

        let rows = sqlx::query_as::<_, FsNode>(&format!(
            "SELECT * FROM fs_node_with_tags WHERE {FILTER} ORDER BY {order} LIMIT $6 OFFSET $7"
        ))
        .bind(user_id)
        .bind(&prefix)
        .bind(query.tags)
        .bind(query.match_all)
        .bind(&suffix)
        .bind(query.limit)
        .bind(query.offset)
        .fetch_all(&**db)
        .await?;

        Ok((rows, total))
    }

    /// Write (upsert) a document by node id. Used by the CRDT persist loop
    /// where the owner has already been verified at room-load time. Returns
    /// `NotFound` if the id does not exist or the document was removed.
    pub async fn write_by_id(
        db: &Database,
        id: Uuid,
        content: Option<&str>,
    ) -> Result<FsNode, FsError> {
        let node = sqlx::query_as::<_, FsNode>(
            "UPDATE fs_node SET content = $1 \
             WHERE id = $2 AND type = 'document' \
               AND locked_at IS NULL AND archived_at IS NULL \
             RETURNING *",
        )
        .bind(content)
        .bind(id)
        .fetch_optional(&**db)
        .await?;

        match node {
            Some(n) => Ok(n),
            // Distinguish "locked" from "gone" so callers can report honestly.
            None => {
                let locked: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM fs_node \
                     WHERE id = $1 AND locked_at IS NOT NULL AND archived_at IS NULL)",
                )
                .bind(id)
                .fetch_one(&**db)
                .await?;
                if locked {
                    Err(FsError::Locked(format!("node {id}")))
                } else {
                    Err(FsError::NotFound(format!("node {id} not found")))
                }
            }
        }
    }

    /// List the children of a folder: its direct children, or with
    /// `opts.deep` (or a tag filter) everything beneath it.
    pub async fn ls(
        db: &Database,
        path: &FsPath,
        opts: &LsOptions,
        user_id: Uuid,
    ) -> Result<Vec<FsNode>, FsError> {
        let res = Self::resolve(db, path, user_id).await?;
        let folder_id = match res.state {
            ResolveState::Folder => res.node.map(|n| n.id()),
            ResolveState::Document => return Err(FsError::NotAFolder(path.to_string())),
            ResolveState::Nothing => return Err(FsError::NotFound(path.to_string())),
        };

        let prefix = if path.as_str() == "/" {
            "/".to_string()
        } else {
            format!("{path}/")
        };

        // Tag filter → flat list of nodes at/under `path` whose *effective* tags
        // (own ∪ inherited from ancestor folders) match. Applies to both shallow
        // and deep listing: a filter means "show what matches, wherever it is".
        if !opts.tags.is_empty() {
            let query = if opts.match_all {
                "SELECT * FROM fs_node_with_tags \
                 WHERE user_id = $1 AND path LIKE $2 AND effective_tags @> $3 ORDER BY path"
            } else {
                "SELECT * FROM fs_node_with_tags \
                 WHERE user_id = $1 AND path LIKE $2 AND effective_tags && $3 ORDER BY path"
            };
            return Ok(sqlx::query_as::<_, FsNode>(query)
                .bind(user_id)
                .bind(format!("{}%", escape_like(&prefix)))
                .bind(&opts.tags)
                .fetch_all(&**db)
                .await?);
        }

        if opts.deep {
            return Ok(sqlx::query_as::<_, FsNode>(
                "SELECT * FROM fs_node_with_tags \
                 WHERE user_id = $1 AND path LIKE $2 ORDER BY path",
            )
            .bind(user_id)
            .bind(format!("{}%", escape_like(&prefix)))
            .fetch_all(&**db)
            .await?);
        }

        // Folders first, then byte order, as the tree renders them.
        Ok(sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags \
             WHERE user_id = $1 AND parent_id IS NOT DISTINCT FROM $2 \
             ORDER BY (type = 'folder') DESC, path COLLATE \"C\"",
        )
        .bind(user_id)
        .bind(folder_id)
        .fetch_all(&**db)
        .await?)
    }

    /// Create a folder, and any missing folders above it. Succeeds if the
    /// folder already exists.
    pub async fn mkdir(db: &Database, path: &FsPath, user_id: Uuid) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot mkdir root".into()));
        }

        let mut tx = db.begin().await?;
        let id = Self::ensure_folder(&mut tx, path, user_id)
            .await?
            .ok_or_else(|| FsError::InvalidPath(format!("cannot create folder at {path}")))?;
        let node = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node_with_tags WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;

        Ok(node)
    }

    /// Remove a node within the user's pack by archiving it, with everything
    /// beneath it when `opts.recursive`. Rows are kept; they stop being
    /// visible and their path becomes free.
    pub async fn rm(
        db: &Database,
        path: &FsPath,
        opts: &RmOptions,
        user_id: Uuid,
    ) -> Result<(), FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot remove root".into()));
        }
        let mut tx = db.begin().await?;

        let node = Self::resolve_with(&mut *tx, path, user_id)
            .await?
            .node
            .ok_or_else(|| FsError::NotFound(path.to_string()))?;

        // The subtree by parent links, not by path pattern. Row locks keep a
        // concurrent lock or move from slipping in before the archive.
        let subtree: Vec<(Uuid, String, bool)> = sqlx::query_as(
            "WITH RECURSIVE sub AS ( \
                 SELECT id FROM fs_node WHERE id = $1 \
                 UNION ALL \
                 SELECT c.id FROM fs_node c JOIN sub ON c.parent_id = sub.id \
                 WHERE c.archived_at IS NULL \
             ) \
             SELECT n.id, n.path, n.locked_at IS NOT NULL \
             FROM fs_node n JOIN sub ON sub.id = n.id \
             ORDER BY n.path \
             FOR UPDATE OF n",
        )
        .bind(node.id())
        .fetch_all(&mut *tx)
        .await?;

        // A recursive rm must not be a lock bypass: refuse the whole delete
        // if the node or any descendant document is locked.
        if let Some((_, locked_path, _)) = subtree.iter().find(|(_, _, locked)| *locked) {
            return Err(FsError::Locked(locked_path.clone()));
        }
        if node.is_folder() && !opts.recursive && subtree.len() > 1 {
            return Err(FsError::NotEmpty(path.to_string()));
        }

        let ids: Vec<Uuid> = subtree.into_iter().map(|(id, _, _)| id).collect();
        DocumentChunk::archive_for_nodes(&mut *tx, &ids).await?;
        sqlx::query("UPDATE fs_node SET archived_at = NOW() WHERE id = ANY($1)")
            .bind(&ids)
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Move/rename a node within a pack, creating any missing folders above
    /// the destination. Only the moved row is written; the trigger re-derives
    /// the path of everything beneath it.
    pub async fn mv(
        db: &Database,
        src: &FsPath,
        dst: &FsPath,
        user_id: Uuid,
    ) -> Result<FsNode, FsError> {
        if src.as_str() == "/" || dst.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot move root".into()));
        }
        if dst.starts_with(&format!("{src}/")) {
            return Err(FsError::InvalidPath(
                "cannot move into a subdirectory of itself".into(),
            ));
        }

        let mut tx = db.begin().await?;

        let node = Self::resolve_with(&mut *tx, src, user_id)
            .await?
            .node
            .ok_or_else(|| FsError::NotFound(src.to_string()))?;

        if Self::resolve_with(&mut *tx, dst, user_id)
            .await?
            .node
            .is_some()
        {
            return Err(FsError::AlreadyExists(dst.to_string()));
        }
        let parent_id = match dst.parent() {
            Some(parent) => Self::ensure_folder(&mut tx, &parent, user_id).await?,
            None => None,
        };

        sqlx::query("UPDATE fs_node SET parent_id = $1, name = $2 WHERE id = $3")
            .bind(parent_id)
            .bind(dst.name())
            .bind(node.id())
            .execute(&mut *tx)
            .await
            .map_err(|e| tree_error(e, dst))?;

        let moved = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node_with_tags WHERE id = $1")
            .bind(node.id())
            .fetch_one(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok(moved)
    }

    /// Get metadata for a path within a pack — including its own and
    /// effective (inherited) tags, so agents can read tags without `cat`.
    pub async fn stat(db: &Database, path: &FsPath, user_id: Uuid) -> Result<FsStat, FsError> {
        let resolved = Self::resolve(db, path, user_id).await?;

        match (resolved.state, resolved.node) {
            (_, Some(n)) => Ok(FsStat {
                path: n.path().clone(),
                node_type: n.node_type(),
                size: n.content().map(|c| c.len()),
                tags: n.tags().to_vec(),
                effective_tags: n.effective_tags().to_vec(),
                locked: n.is_locked(),
                created_at: *n.created_at(),
                updated_at: *n.updated_at(),
            }),
            // The root has no row: report the span of what it holds.
            (ResolveState::Folder, None) => {
                let (created_at, updated_at): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
                    sqlx::query_as(
                        "SELECT MIN(created_at), MAX(updated_at) FROM fs_node \
                         WHERE user_id = $1 AND archived_at IS NULL",
                    )
                    .bind(user_id)
                    .fetch_one(&**db)
                    .await?;
                Ok(FsStat {
                    path: path.clone(),
                    node_type: FsNodeType::Folder,
                    size: None,
                    tags: Vec::new(),
                    effective_tags: Vec::new(),
                    locked: false,
                    created_at: created_at.unwrap_or_else(Utc::now),
                    updated_at: updated_at.unwrap_or_else(Utc::now),
                })
            }
            _ => Err(FsError::NotFound(path.to_string())),
        }
    }

    /// Export all nodes across every user's pack. Admin-only usage.
    pub async fn dump(db: &Database) -> Result<Vec<FsNode>, FsError> {
        Ok(
            sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node_with_tags ORDER BY user_id, path")
                .fetch_all(&**db)
                .await?,
        )
    }

    /// Total count of nodes across every user's pack. Admin-only usage.
    pub async fn count_all(db: &Database) -> Result<i64, FsError> {
        Ok(
            sqlx::query_scalar("SELECT COUNT(*) FROM fs_node WHERE archived_at IS NULL")
                .fetch_one(&**db)
                .await?,
        )
    }

    /// Replace the tag set on a node. Tag names are validated against the
    /// user's `tag_definition` rows — unknown names are rejected. Duplicates
    /// are collapsed. The node must belong to `user_id` or the call returns
    /// `NotFound`.
    pub async fn set_tags(
        db: &Database,
        id: Uuid,
        tags: &[Tag],
        user_id: Uuid,
    ) -> Result<FsNode, FsError> {
        // Callers hold parse proof (`Tag`); dedup locally, then resolve
        // registry membership in ONE query inside the transaction below, so a
        // tag can't be archived between validation and the junction insert.
        let mut names: Vec<String> = Vec::with_capacity(tags.len());
        for tag in tags {
            if !names.iter().any(|n| n == tag.as_str()) {
                names.push(tag.as_str().to_string());
            }
        }

        let mut tx = db.begin().await?;

        // Ownership: only the owner may retag their node.
        let owns: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM fs_node \
             WHERE id = $1 AND user_id = $2 AND archived_at IS NULL)",
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !owns {
            return Err(FsError::NotFound(format!("node {id} not found")));
        }

        // Resolve names → ids, rejecting any name without an active row.
        let resolved: Vec<(Uuid, String)> = if names.is_empty() {
            Vec::new()
        } else {
            sqlx::query_as(
                "SELECT id, name FROM tag_definition \
                 WHERE user_id = $1 AND name = ANY($2) AND archived_at IS NULL",
            )
            .bind(user_id)
            .bind(&names)
            .fetch_all(&mut *tx)
            .await?
        };
        if resolved.len() != names.len() {
            let known: HashSet<&str> = resolved.iter().map(|(_, n)| n.as_str()).collect();
            let missing = names
                .iter()
                .find(|n| !known.contains(n.as_str()))
                .cloned()
                .unwrap_or_default();
            return Err(FsError::UnknownTag(missing));
        }
        let ids: Vec<Uuid> = resolved.into_iter().map(|(id, _)| id).collect();

        // Replace the junction set.
        sqlx::query("DELETE FROM fs_node_tag WHERE fs_node_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if !ids.is_empty() {
            sqlx::query(
                "INSERT INTO fs_node_tag (fs_node_id, tag_definition_id) \
                 SELECT $1, tid FROM UNNEST($2::uuid[]) AS tid",
            )
            .bind(id)
            .bind(&ids)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;

        let node = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await?;

        node.ok_or_else(|| FsError::NotFound(format!("node {id} not found")))
    }

    /// Lightweight whole-pack listing: `(path, is_folder)` for every node,
    /// optionally filtered by effective tags (ANY overlap, or ALL when
    /// `match_all`). The file-tree sidebar renders on every /files page and
    /// needs nothing else — `ls` through the view would compute two tag
    /// arrays per row and ship every document's content just to list paths.
    pub async fn list_paths(
        db: &Database,
        user_id: Uuid,
        tags: &[String],
        match_all: bool,
    ) -> Result<Vec<(FsPath, bool)>, FsError> {
        let rows: Vec<(FsPath, String)> = if tags.is_empty() {
            sqlx::query_as(
                "SELECT path, type FROM fs_node \
                 WHERE user_id = $1 AND archived_at IS NULL ORDER BY path",
            )
            .bind(user_id)
            .fetch_all(&**db)
            .await?
        } else {
            let query = if match_all {
                "SELECT path, type FROM fs_node_with_tags \
                 WHERE user_id = $1 AND effective_tags @> $2 ORDER BY path"
            } else {
                "SELECT path, type FROM fs_node_with_tags \
                 WHERE user_id = $1 AND effective_tags && $2 ORDER BY path"
            };
            sqlx::query_as(query)
                .bind(user_id)
                .bind(tags)
                .fetch_all(&**db)
                .await?
        };
        Ok(rows
            .into_iter()
            .map(|(path, kind)| (path, kind == "folder"))
            .collect())
    }

    /// The node's own active tag names — a junction-only read for callers that
    /// don't need content (write paths return base-table rows with empty
    /// `tags`, and re-reading the whole document just for names is wasteful).
    pub async fn tag_names(db: &Database, id: Uuid) -> Result<Vec<Tag>, FsError> {
        let rows: Vec<(Tag,)> = sqlx::query_as(
            "SELECT td.name FROM fs_node_tag jt \
             JOIN tag_definition td ON td.id = jt.tag_definition_id \
             WHERE jt.fs_node_id = $1 AND td.archived_at IS NULL \
             ORDER BY td.name",
        )
        .bind(id)
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(n,)| n).collect())
    }

    /// Tag names inherited at `path` from ancestor folders (the path itself
    /// excluded), whether or not anything exists at `path`.
    pub async fn inherited_tag_names(
        db: &Database,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<Vec<String>, FsError> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT td.name \
             FROM fs_node anc \
             JOIN fs_node_tag jt ON jt.fs_node_id = anc.id \
             JOIN tag_definition td ON td.id = jt.tag_definition_id \
             WHERE anc.user_id = $1 \
               AND anc.archived_at IS NULL \
               AND anc.type = 'folder' \
               AND td.archived_at IS NULL \
               AND left($2, length(anc.path) + 1) = anc.path || '/' \
             ORDER BY td.name",
        )
        .bind(user_id)
        .bind(path.as_str())
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(n,)| n).collect())
    }

    /// Ids of nodes whose *effective* tags overlap any of `tags` — for callers
    /// that only need membership (e.g. filtering search hits) and shouldn't
    /// haul full rows with content out of the database.
    pub async fn ids_by_tags(
        db: &Database,
        tags: &[&str],
        user_id: Uuid,
    ) -> Result<Vec<Uuid>, FsError> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let owned: Vec<String> = tags.iter().map(|s| s.to_string()).collect();
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM fs_node_with_tags \
             WHERE user_id = $1 AND effective_tags && $2",
        )
        .bind(user_id)
        .bind(&owned)
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// Find nodes in the user's pack whose *effective* tag set (own tags plus
    /// tags inherited from ancestor folders) overlaps any of the given names
    /// (ANY semantics). So a doc under a folder tagged `project:pack` matches
    /// `project:pack` even without its own tag. Tag names are not validated.
    pub async fn find_by_tags(
        db: &Database,
        tags: &[&str],
        user_id: Uuid,
    ) -> Result<Vec<FsNode>, FsError> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let owned: Vec<String> = tags.iter().map(|s| s.to_string()).collect();
        Ok(sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags \
             WHERE user_id = $1 AND effective_tags && $2 \
             ORDER BY path",
        )
        .bind(user_id)
        .bind(&owned)
        .fetch_all(&**db)
        .await?)
    }

    /// Find documents in the user's pack whose content contains a
    /// `ref:doc:<id>` pointing at the given node.
    pub async fn backlinks_to(
        db: &Database,
        id: Uuid,
        user_id: Uuid,
    ) -> Result<Vec<FsNode>, FsError> {
        let needle = format!("%ref:doc:{id}%");
        Ok(sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags \
             WHERE user_id = $1 \
               AND type = 'document' \
               AND id <> $2 \
               AND content ILIKE $3 \
             ORDER BY path",
        )
        .bind(user_id)
        .bind(id)
        .bind(needle)
        .fetch_all(&**db)
        .await?)
    }
}

// --- Private: usable within a transaction or on the bare pool ---

impl FsNode {
    async fn resolve_with<'e, E>(
        executor: E,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<ResolveResult, FsError>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        if path.as_str() == "/" {
            return Ok(ResolveResult {
                state: ResolveState::Folder,
                node: None,
            });
        }

        let row = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path = $2",
        )
        .bind(user_id)
        .bind(path)
        .fetch_optional(executor)
        .await?;

        Ok(match row {
            Some(node) => ResolveResult {
                state: match node.node_type() {
                    FsNodeType::Document => ResolveState::Document,
                    FsNodeType::Folder => ResolveState::Folder,
                },
                node: Some(node),
            },
            None => ResolveResult {
                state: ResolveState::Nothing,
                node: None,
            },
        })
    }

    /// Make sure a live folder exists at `path`, creating it and any missing
    /// folders above it. Returns its id, or `None` for the root. Fails with
    /// `NotAFolder` if a document is in the way.
    async fn ensure_folder(
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<Option<Uuid>, FsError> {
        let mut parent_id: Option<Uuid> = None;

        let mut folders = path.ancestors();
        folders.push(path.clone());
        for folder in folders {
            if folder.as_str() == "/" {
                continue;
            }

            let created: Option<Uuid> = sqlx::query_scalar(
                "INSERT INTO fs_node (user_id, parent_id, name, type) \
                 VALUES ($1, $2, $3, 'folder') \
                 ON CONFLICT (user_id, parent_id, name) WHERE archived_at IS NULL \
                 DO NOTHING \
                 RETURNING id",
            )
            .bind(user_id)
            .bind(parent_id)
            .bind(folder.name())
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| tree_error(e, &folder))?;

            let id = match created {
                Some(id) => id,
                None => {
                    let existing: Option<(Uuid, String)> = sqlx::query_as(
                        "SELECT id, type FROM fs_node \
                         WHERE user_id = $1 AND parent_id IS NOT DISTINCT FROM $2 \
                           AND name = $3 AND archived_at IS NULL",
                    )
                    .bind(user_id)
                    .bind(parent_id)
                    .bind(folder.name())
                    .fetch_optional(&mut **tx)
                    .await?;
                    match existing {
                        Some((id, kind)) if kind == "folder" => id,
                        Some(_) => return Err(FsError::NotAFolder(folder.to_string())),
                        None => {
                            return Err(FsError::InvalidPath(format!(
                                "cannot create folder at {folder}"
                            )))
                        }
                    }
                }
            };
            parent_id = Some(id);
        }

        Ok(parent_id)
    }
}

// --- Options ---

/// What [`FsNode::list_documents`] sorts by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DocumentSort {
    #[default]
    Path,
    UpdatedAt,
    CreatedAt,
}

/// One page request for [`FsNode::list_documents`].
#[derive(Debug, Clone, Copy)]
pub struct ListDocumentsQuery<'a> {
    pub under: Option<&'a FsPath>,
    /// Only documents whose name ends with this, such as an extension.
    pub name_suffix: Option<&'a str>,
    pub tags: &'a [String],
    pub match_all: bool,
    pub sort_by: DocumentSort,
    pub descending: bool,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default)]
pub struct LsOptions {
    pub deep: bool,
    /// When non-empty, `ls` returns a flat list of nodes at/under the path whose
    /// effective tags (own ∪ inherited) match — backs the file-viewer filter.
    pub tags: Vec<String>,
    /// Tag match mode: `true` = must carry ALL `tags`; `false` = ANY overlap.
    pub match_all: bool,
}

#[derive(Debug, Default)]
pub struct RmOptions {
    pub recursive: bool,
}

// --- Related types ---

#[derive(Debug, Clone, Serialize)]
pub struct FsStat {
    pub path: FsPath,
    pub node_type: FsNodeType,
    pub size: Option<usize>,
    /// Own (directly-assigned) active tags.
    pub tags: Vec<String>,
    /// Own tags plus tags inherited from ancestor folders.
    pub effective_tags: Vec<String>,
    /// True when the document is locked against edits/deletion.
    pub locked: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveState {
    Document,
    /// A folder. The root is a folder with no node.
    Folder,
    Nothing,
}

#[derive(Debug, Clone)]
pub struct ResolveResult {
    pub state: ResolveState,
    pub node: Option<FsNode>,
}
