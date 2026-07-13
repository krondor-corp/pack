use std::collections::{HashMap, HashSet};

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

    /// True if this is a virtual (synthesized) node — not backed by a DB row.
    pub fn is_virtual(&self) -> bool {
        self.id.is_nil()
    }

    /// Construct a virtual folder entry for `ls` results.
    fn virtual_folder(
        user_id: Uuid,
        path: FsPath,
        created_at: DateTime<Utc>,
        updated_at: DateTime<Utc>,
    ) -> Self {
        Self {
            id: Uuid::nil(),
            user_id,
            path,
            node_type: "folder".to_string(),
            content: None,
            tags: Vec::new(),
            effective_tags: Vec::new(),
            locked_at: None,
            created_at,
            updated_at,
        }
    }
}

// --- Operations ---
//
// Every path-based method takes a `user_id: Uuid` — all state is scoped to
// the calling user's pack. Cross-user access by path or by id returns
// `NotFound` to hide existence (see T-064).

/// Escape LIKE metacharacters in a path before embedding it in a pattern.
/// Without this, `_`/`%` in a folder name act as wildcards — `ls /my_notes`
/// would leak `/my-notes/*` children and `rm -r` would delete them.
fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

impl FsNode {
    /// Resolve the state of a path within a user's pack.
    pub async fn resolve(
        db: &Database,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<ResolveResult, FsError> {
        let row = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path = $2",
        )
        .bind(user_id)
        .bind(path)
        .fetch_optional(&**db)
        .await?;

        if let Some(node) = row {
            let state = match node.node_type() {
                FsNodeType::Document => ResolveState::Document,
                FsNodeType::Folder => ResolveState::Folder,
            };
            return Ok(ResolveResult {
                state,
                node: Some(node),
            });
        }

        let has_children: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM fs_node WHERE user_id = $1 AND path LIKE $2)",
        )
        .bind(user_id)
        .bind(format!("{}/%", escape_like(path.as_str())))
        .fetch_one(&**db)
        .await?;

        if has_children {
            return Ok(ResolveResult {
                state: ResolveState::Virtual,
                node: None,
            });
        }

        Ok(ResolveResult {
            state: ResolveState::Nothing,
            node: None,
        })
    }

    /// Write (upsert) a document in the user's pack.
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

        let resolved = Self::resolve_with(&mut *tx, path, user_id).await?;

        let node = match resolved.state {
            ResolveState::Document => {
                let existing = resolved.node.unwrap();
                if existing.is_locked() {
                    return Err(FsError::Locked(path.to_string()));
                }
                sqlx::query_as::<_, FsNode>(
                    "UPDATE fs_node SET content = $1 WHERE id = $2 RETURNING *",
                )
                .bind(content)
                .bind(existing.id())
                .fetch_one(&mut *tx)
                .await?
            }
            ResolveState::Folder => {
                return Err(FsError::NotADocument(path.to_string()));
            }
            ResolveState::Virtual => {
                return Err(FsError::NotADocument(format!("{path} is a virtual folder")));
            }
            ResolveState::Nothing => {
                savepoint(&mut tx, "write_doc").await?;

                let insert = sqlx::query_as::<_, FsNode>(
                    "INSERT INTO fs_node (user_id, path, type, content) \
                     VALUES ($1, $2, 'document', $3) RETURNING *",
                )
                .bind(user_id)
                .bind(path)
                .bind(content)
                .fetch_one(&mut *tx)
                .await;

                match insert {
                    Ok(node) => {
                        release(&mut tx, "write_doc").await?;
                        node
                    }
                    Err(_) => {
                        rollback_to(&mut tx, "write_doc").await?;

                        let recheck = Self::resolve_with(&mut *tx, path, user_id).await?;
                        match recheck.state {
                            ResolveState::Document => {
                                sqlx::query_as::<_, FsNode>(
                                    "UPDATE fs_node SET content = $1 WHERE id = $2 RETURNING *",
                                )
                                .bind(content)
                                .bind(recheck.node.unwrap().id())
                                .fetch_one(&mut *tx)
                                .await?
                            }
                            _ => {
                                return Err(FsError::InvalidPath(format!(
                                    "cannot write to {path}: path conflict"
                                )));
                            }
                        }
                    }
                }
            }
        };

        tx.commit().await?;

        Ok(node)
    }

    /// Write (upsert) a document by node id. Used by the CRDT persist loop
    /// where the owner has already been verified at room-load time. Returns
    /// `NotFound` if the id does not exist.
    pub async fn write_by_id(
        db: &Database,
        id: Uuid,
        content: Option<&str>,
    ) -> Result<FsNode, FsError> {
        let node = sqlx::query_as::<_, FsNode>(
            "UPDATE fs_node SET content = $1 \
             WHERE id = $2 AND type = 'document' AND locked_at IS NULL RETURNING *",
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
                    "SELECT EXISTS(SELECT 1 FROM fs_node WHERE id = $1 AND locked_at IS NOT NULL)",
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

    /// List children of a path. Derives virtual folders from deeper descendants.
    pub async fn ls(
        db: &Database,
        path: &FsPath,
        opts: &LsOptions,
        user_id: Uuid,
    ) -> Result<Vec<FsNode>, FsError> {
        let res = Self::resolve(db, path, user_id).await?;
        match res.state {
            ResolveState::Folder | ResolveState::Virtual => {}
            ResolveState::Document => return Err(FsError::NotAFolder(path.to_string())),
            ResolveState::Nothing => {
                if path.as_str() != "/" {
                    return Err(FsError::NotFound(path.to_string()));
                }
            }
        }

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

        let all = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path LIKE $2 ORDER BY path",
        )
        .bind(user_id)
        .bind(format!("{}%", escape_like(&prefix)))
        .fetch_all(&**db)
        .await?;

        if opts.deep {
            return Ok(all);
        }

        let prefix_len = prefix.len();
        let mut direct: HashMap<String, FsNode> = HashMap::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut virtual_times: HashMap<String, (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();

        for node in &all {
            let rel = &node.path().as_str()[prefix_len..];
            let segment = match rel.split('/').next() {
                Some(s) if !s.is_empty() => s,
                _ => continue,
            };

            if !rel.contains('/') {
                direct.insert(segment.to_string(), node.clone());
                seen.insert(segment.to_string());
            } else if seen.insert(segment.to_string()) && !direct.contains_key(segment) {
                virtual_times.insert(
                    segment.to_string(),
                    (*node.created_at(), *node.updated_at()),
                );
            } else if !direct.contains_key(segment) {
                if let Some(times) = virtual_times.get_mut(segment) {
                    if node.created_at() < &times.0 {
                        times.0 = *node.created_at();
                    }
                    if node.updated_at() > &times.1 {
                        times.1 = *node.updated_at();
                    }
                }
            }
        }

        let mut result: Vec<FsNode> = direct.into_values().collect();

        for (segment, (created, updated)) in virtual_times {
            let vpath = FsPath::new(&format!("{prefix}{segment}")).expect("derived path is valid");
            result.push(FsNode::virtual_folder(user_id, vpath, created, updated));
        }

        result.sort_by(|a, b| {
            b.is_folder()
                .cmp(&a.is_folder())
                .then_with(|| a.path().as_str().cmp(b.path().as_str()))
        });

        Ok(result)
    }

    /// Create a folder sentinel in the user's pack.
    pub async fn mkdir(db: &Database, path: &FsPath, user_id: Uuid) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot mkdir root".into()));
        }

        let mut tx = db.begin().await?;

        savepoint(&mut tx, "mkdir_create").await?;

        let insert = sqlx::query_as::<_, FsNode>(
            "INSERT INTO fs_node (user_id, path, type) VALUES ($1, $2, 'folder') RETURNING *",
        )
        .bind(user_id)
        .bind(path)
        .fetch_one(&mut *tx)
        .await;

        let node = match insert {
            Ok(node) => {
                release(&mut tx, "mkdir_create").await?;
                node
            }
            Err(_) => {
                rollback_to(&mut tx, "mkdir_create").await?;

                let resolved = Self::resolve_with(&mut *tx, path, user_id).await?;
                match resolved.state {
                    ResolveState::Folder => resolved.node.unwrap(),
                    ResolveState::Virtual => {
                        savepoint(&mut tx, "mkdir_promote").await?;

                        let promoted = sqlx::query_as::<_, FsNode>(
                            "INSERT INTO fs_node (user_id, path, type) \
                             VALUES ($1, $2, 'folder') \
                             ON CONFLICT (user_id, path) DO NOTHING RETURNING *",
                        )
                        .bind(user_id)
                        .bind(path)
                        .fetch_optional(&mut *tx)
                        .await;

                        match promoted {
                            Ok(Some(node)) => {
                                release(&mut tx, "mkdir_promote").await?;
                                node
                            }
                            _ => {
                                rollback_to(&mut tx, "mkdir_promote").await?;
                                sqlx::query_as::<_, FsNode>(
                                    "SELECT * FROM fs_node WHERE user_id = $1 AND path = $2",
                                )
                                .bind(user_id)
                                .bind(path)
                                .fetch_one(&mut *tx)
                                .await?
                            }
                        }
                    }
                    ResolveState::Document => {
                        return Err(FsError::NotAFolder(path.to_string()));
                    }
                    ResolveState::Nothing => {
                        return Err(FsError::InvalidPath(format!(
                            "cannot create folder at {path}"
                        )));
                    }
                }
            }
        };

        tx.commit().await?;

        Ok(node)
    }

    /// Remove a node (and optionally its descendants) within the user's pack.
    pub async fn rm(
        db: &Database,
        path: &FsPath,
        opts: &RmOptions,
        user_id: Uuid,
    ) -> Result<(), FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot remove root".into()));
        }

        let res = Self::resolve(db, path, user_id).await?;

        match res.state {
            ResolveState::Nothing => return Err(FsError::NotFound(path.to_string())),
            ResolveState::Document => {
                if res.node.as_ref().is_some_and(|n| n.is_locked()) {
                    return Err(FsError::Locked(path.to_string()));
                }
                let mut tx = db.begin().await?;
                DocumentChunk::archive_by_path(&mut *tx, user_id, path.as_str()).await?;
                sqlx::query("DELETE FROM fs_node WHERE user_id = $1 AND path = $2")
                    .bind(user_id)
                    .bind(path)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
            ResolveState::Folder | ResolveState::Virtual => {
                let prefix = format!("{}/%", escape_like(path.as_str()));

                // A recursive rm must not be a lock bypass: refuse the whole
                // delete if any descendant document is locked.
                let locked_descendant: Option<String> = sqlx::query_scalar(
                    "SELECT path FROM fs_node \
                     WHERE user_id = $1 AND path LIKE $2 AND locked_at IS NOT NULL \
                     LIMIT 1",
                )
                .bind(user_id)
                .bind(&prefix)
                .fetch_optional(&**db)
                .await?;
                if let Some(locked_path) = locked_descendant {
                    return Err(FsError::Locked(locked_path));
                }

                if !opts.recursive {
                    let has_children: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM fs_node WHERE user_id = $1 AND path LIKE $2)",
                    )
                    .bind(user_id)
                    .bind(&prefix)
                    .fetch_one(&**db)
                    .await?;

                    if has_children {
                        return Err(FsError::NotEmpty(path.to_string()));
                    }
                }

                let mut tx = db.begin().await?;
                DocumentChunk::archive_by_path_prefix(&mut *tx, user_id, path.as_str(), &prefix)
                    .await?;
                sqlx::query(
                    "DELETE FROM fs_node \
                     WHERE user_id = $1 AND (path = $2 OR path LIKE $3)",
                )
                .bind(user_id)
                .bind(path)
                .bind(&prefix)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
            }
        }

        Ok(())
    }

    /// Move/rename a node (and all descendants for folders) within a pack.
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

        let src_res = Self::resolve_with(&mut *tx, src, user_id).await?;
        if src_res.state == ResolveState::Nothing {
            return Err(FsError::NotFound(src.to_string()));
        }

        let dst_res = Self::resolve_with(&mut *tx, dst, user_id).await?;
        if dst_res.state != ResolveState::Nothing {
            return Err(FsError::AlreadyExists(dst.to_string()));
        }

        let src_prefix = format!("{src}/");
        let src_len = src.len() as i32;

        sqlx::query(
            "UPDATE fs_node SET path = $1, updated_at = NOW() \
             WHERE user_id = $2 AND path = $3",
        )
        .bind(dst)
        .bind(user_id)
        .bind(src)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "UPDATE fs_node SET path = $1 || substr(path, $2 + 1), updated_at = NOW() \
             WHERE user_id = $3 AND path LIKE $4",
        )
        .bind(dst)
        .bind(src_len)
        .bind(user_id)
        .bind(format!("{}%", escape_like(&src_prefix)))
        .execute(&mut *tx)
        .await?;

        let node = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path = $2",
        )
        .bind(user_id)
        .bind(dst)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(node)
    }

    /// Get metadata for a path within a pack — including its own and
    /// effective (inherited) tags, so agents can read tags without `cat`.
    pub async fn stat(db: &Database, path: &FsPath, user_id: Uuid) -> Result<FsStat, FsError> {
        let resolved = Self::resolve(db, path, user_id).await?;

        match resolved.state {
            ResolveState::Document | ResolveState::Folder => {
                let n = resolved.node.unwrap();
                Ok(FsStat {
                    path: n.path().clone(),
                    node_type: n.node_type(),
                    size: n.content().map(|c| c.len()),
                    tags: n.tags().to_vec(),
                    effective_tags: n.effective_tags().to_vec(),
                    locked: n.is_locked(),
                    created_at: *n.created_at(),
                    updated_at: *n.updated_at(),
                })
            }
            ResolveState::Virtual => {
                let prefix = format!("{}/%", escape_like(path.as_str()));
                let row: Option<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
                    "SELECT MIN(created_at), MAX(updated_at) FROM fs_node \
                     WHERE user_id = $1 AND path LIKE $2",
                )
                .bind(user_id)
                .bind(&prefix)
                .fetch_optional(&**db)
                .await?;

                let (created_at, updated_at) = row.unwrap_or((Utc::now(), Utc::now()));
                // No row of its own → no own tags, but ancestors still apply.
                let effective_tags = Self::inherited_tag_names(db, path, user_id).await?;
                Ok(FsStat {
                    path: path.clone(),
                    node_type: FsNodeType::Folder,
                    size: None,
                    tags: Vec::new(),
                    effective_tags,
                    locked: false,
                    created_at,
                    updated_at,
                })
            }
            ResolveState::Nothing => Err(FsError::NotFound(path.to_string())),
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
        Ok(sqlx::query_scalar("SELECT COUNT(*) FROM fs_node")
            .fetch_one(&**db)
            .await?)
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
            "SELECT EXISTS(SELECT 1 FROM fs_node WHERE id = $1 AND user_id = $2)",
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
            sqlx::query_as("SELECT path, type FROM fs_node WHERE user_id = $1 ORDER BY path")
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
    /// excluded). Works for virtual paths too — inheritance flows from real
    /// ancestor rows regardless of whether `path` has a row of its own.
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

// --- Private: resolve usable within a transaction or bare pool ---

impl FsNode {
    async fn resolve_with<'e, E>(
        executor: E,
        path: &FsPath,
        user_id: Uuid,
    ) -> Result<ResolveResult, FsError>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let row = sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node_with_tags WHERE user_id = $1 AND path = $2",
        )
        .bind(user_id)
        .bind(path)
        .fetch_optional(executor)
        .await?;

        if let Some(node) = row {
            let state = match node.node_type() {
                FsNodeType::Document => ResolveState::Document,
                FsNodeType::Folder => ResolveState::Folder,
            };
            return Ok(ResolveResult {
                state,
                node: Some(node),
            });
        }

        Ok(ResolveResult {
            state: ResolveState::Nothing,
            node: None,
        })
    }
}

// --- Options ---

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
    Folder,
    Virtual,
    Nothing,
}

#[derive(Debug, Clone)]
pub struct ResolveResult {
    pub state: ResolveState,
    pub node: Option<FsNode>,
}

// --- Savepoint helpers ---

async fn savepoint(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    name: &str,
) -> Result<(), FsError> {
    sqlx::query(&format!("SAVEPOINT {name}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn release(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    name: &str,
) -> Result<(), FsError> {
    sqlx::query(&format!("RELEASE SAVEPOINT {name}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn rollback_to(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    name: &str,
) -> Result<(), FsError> {
    sqlx::query(&format!("ROLLBACK TO SAVEPOINT {name}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}
