use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::database::types::FsPath;
use crate::database::Database;
use crate::tags::{self, ValidateError};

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
    #[error(transparent)]
    Tag(#[from] ValidateError),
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

/// A filesystem node — either a document or folder.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct FsNode {
    id: Uuid,
    path: FsPath,
    #[sqlx(rename = "type")]
    node_type: String,
    content: Option<String>,
    tags: Vec<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

// --- Accessors ---

impl FsNode {
    pub fn id(&self) -> Uuid {
        self.id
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

    pub fn tags(&self) -> &[String] {
        &self.tags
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
    fn virtual_folder(path: FsPath, created_at: DateTime<Utc>, updated_at: DateTime<Utc>) -> Self {
        Self {
            id: Uuid::nil(),
            path,
            node_type: "folder".to_string(),
            content: None,
            tags: Vec::new(),
            created_at,
            updated_at,
        }
    }
}

// --- Operations ---

impl FsNode {
    /// Resolve the state of a path: Document, Folder, Virtual, or Nothing.
    pub async fn resolve(db: &Database, path: &FsPath) -> Result<ResolveResult, FsError> {
        let row = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path = $1")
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

        // No exact row — check if descendants exist (virtual folder)
        let has_children: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM fs_node WHERE path LIKE $1)")
                .bind(format!("{path}/%"))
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

    /// Write (upsert) a document. No parent sentinels are created — parent
    /// paths are derived as virtual folders by `ls`.
    pub async fn write(
        db: &Database,
        path: &FsPath,
        content: Option<&str>,
    ) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot write to root".into()));
        }

        let mut tx = db.begin().await?;

        let resolved = Self::resolve_with(&mut *tx, path).await?;

        let node = match resolved.state {
            ResolveState::Document => {
                // Exists — update content
                sqlx::query_as::<_, FsNode>(
                    "UPDATE fs_node SET content = $1 WHERE id = $2 RETURNING *",
                )
                .bind(content)
                .bind(resolved.node.unwrap().id())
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
                // New document — insert with savepoint for conflict safety
                savepoint(&mut tx, "write_doc").await?;

                let insert = sqlx::query_as::<_, FsNode>(
                    "INSERT INTO fs_node (path, type, content) VALUES ($1, 'document', $2) RETURNING *",
                )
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

                        // Race: someone else wrote here — re-resolve
                        let recheck = Self::resolve_with(&mut *tx, path).await?;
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

    /// Read a document at the given path.
    pub async fn cat(db: &Database, path: &FsPath) -> Result<FsNode, FsError> {
        let node = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path = $1")
            .bind(path)
            .fetch_optional(&**db)
            .await?;

        match node {
            Some(n) if n.is_document() => Ok(n),
            Some(_) => Err(FsError::NotADocument(path.to_string())),
            None => Err(FsError::NotFound(path.to_string())),
        }
    }

    /// Read a document by its UUID.
    pub async fn cat_by_id(db: &Database, id: Uuid) -> Result<FsNode, FsError> {
        let node = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await?;

        match node {
            Some(n) if n.is_document() => Ok(n),
            Some(n) => Err(FsError::NotADocument(n.path().to_string())),
            None => Err(FsError::NotFound(format!("node {id} not found"))),
        }
    }

    /// List children of a path. Derives virtual folders from deeper descendants.
    pub async fn ls(
        db: &Database,
        path: &FsPath,
        opts: &LsOptions,
    ) -> Result<Vec<FsNode>, FsError> {
        let res = Self::resolve(db, path).await?;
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

        // Fetch all descendants
        let all =
            sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path LIKE $1 ORDER BY path")
                .bind(format!("{prefix}%"))
                .fetch_all(&**db)
                .await?;

        if opts.deep {
            return Ok(all);
        }

        // Shallow: derive direct children + virtual folders
        let prefix_len = prefix.len();
        let mut direct: HashMap<String, FsNode> = HashMap::new();
        let mut seen: HashSet<String> = HashSet::new();
        // Track earliest/latest timestamps per virtual segment
        let mut virtual_times: HashMap<String, (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();

        for node in &all {
            let rel = &node.path().as_str()[prefix_len..];
            let segment = match rel.split('/').next() {
                Some(s) if !s.is_empty() => s,
                _ => continue,
            };

            if !rel.contains('/') {
                // Direct child — real row
                direct.insert(segment.to_string(), node.clone());
                seen.insert(segment.to_string());
            } else {
                // Deeper descendant — track for virtual folder derivation
                if seen.insert(segment.to_string()) && !direct.contains_key(segment) {
                    virtual_times.insert(
                        segment.to_string(),
                        (*node.created_at(), *node.updated_at()),
                    );
                } else if !direct.contains_key(segment) {
                    // Update timestamps: earliest created_at, latest updated_at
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
        }

        let mut result: Vec<FsNode> = direct.into_values().collect();

        for (segment, (created, updated)) in virtual_times {
            let vpath = FsPath::new(&format!("{prefix}{segment}")).expect("derived path is valid");
            result.push(FsNode::virtual_folder(vpath, created, updated));
        }

        // Folders first, then by path
        result.sort_by(|a, b| {
            b.is_folder()
                .cmp(&a.is_folder())
                .then_with(|| a.path().as_str().cmp(b.path().as_str()))
        });

        Ok(result)
    }

    /// Create a folder sentinel. Only creates the target — parents stay virtual.
    pub async fn mkdir(db: &Database, path: &FsPath) -> Result<FsNode, FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot mkdir root".into()));
        }

        let mut tx = db.begin().await?;

        // Try insert with savepoint
        savepoint(&mut tx, "mkdir_create").await?;

        let insert = sqlx::query_as::<_, FsNode>(
            "INSERT INTO fs_node (path, type) VALUES ($1, 'folder') RETURNING *",
        )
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

                // Resolve to understand why
                let resolved = Self::resolve_with(&mut *tx, path).await?;
                match resolved.state {
                    ResolveState::Folder => {
                        // Idempotent — already a sentinel
                        resolved.node.unwrap()
                    }
                    ResolveState::Virtual => {
                        // Promote virtual → sentinel
                        savepoint(&mut tx, "mkdir_promote").await?;

                        let promoted = sqlx::query_as::<_, FsNode>(
                            "INSERT INTO fs_node (path, type) VALUES ($1, 'folder') ON CONFLICT (path) DO NOTHING RETURNING *",
                        )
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
                                // onConflict hit — fetch existing
                                sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path = $1")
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

    /// Remove a node (and optionally its descendants).
    pub async fn rm(db: &Database, path: &FsPath, opts: &RmOptions) -> Result<(), FsError> {
        if path.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot remove root".into()));
        }

        let res = Self::resolve(db, path).await?;

        match res.state {
            ResolveState::Nothing => return Err(FsError::NotFound(path.to_string())),
            ResolveState::Document => {
                let mut tx = db.begin().await?;
                sqlx::query(
                    "UPDATE document_chunk SET archived_at = NOW() \
                     WHERE fs_node_id = (SELECT id FROM fs_node WHERE path = $1) \
                       AND archived_at IS NULL",
                )
                .bind(path)
                .execute(&mut *tx)
                .await?;
                sqlx::query("DELETE FROM fs_node WHERE path = $1")
                    .bind(path)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
            ResolveState::Folder | ResolveState::Virtual => {
                let prefix = format!("{path}/%");

                if !opts.recursive {
                    let has_children: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM fs_node WHERE path LIKE $1)",
                    )
                    .bind(&prefix)
                    .fetch_one(&**db)
                    .await?;

                    if has_children {
                        return Err(FsError::NotEmpty(path.to_string()));
                    }
                }

                let mut tx = db.begin().await?;
                sqlx::query(
                    "UPDATE document_chunk SET archived_at = NOW() \
                     WHERE fs_node_id IN ( \
                         SELECT id FROM fs_node WHERE path = $1 OR path LIKE $2 \
                     ) AND archived_at IS NULL",
                )
                .bind(path)
                .bind(&prefix)
                .execute(&mut *tx)
                .await?;
                sqlx::query("DELETE FROM fs_node WHERE path = $1 OR path LIKE $2")
                    .bind(path)
                    .bind(&prefix)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
        }

        Ok(())
    }

    /// Move/rename a node (and all descendants for folders).
    pub async fn mv(db: &Database, src: &FsPath, dst: &FsPath) -> Result<FsNode, FsError> {
        if src.as_str() == "/" || dst.as_str() == "/" {
            return Err(FsError::InvalidPath("cannot move root".into()));
        }

        if dst.starts_with(&format!("{src}/")) {
            return Err(FsError::InvalidPath(
                "cannot move into a subdirectory of itself".into(),
            ));
        }

        let mut tx = db.begin().await?;

        let src_res = Self::resolve_with(&mut *tx, src).await?;
        if src_res.state == ResolveState::Nothing {
            return Err(FsError::NotFound(src.to_string()));
        }

        let dst_res = Self::resolve_with(&mut *tx, dst).await?;
        if dst_res.state != ResolveState::Nothing {
            return Err(FsError::AlreadyExists(dst.to_string()));
        }

        let src_prefix = format!("{src}/");
        let src_len = src.len() as i32;

        // Move the node itself
        sqlx::query("UPDATE fs_node SET path = $1, updated_at = NOW() WHERE path = $2")
            .bind(dst)
            .bind(src)
            .execute(&mut *tx)
            .await?;

        // Move all descendants
        sqlx::query(
            "UPDATE fs_node SET path = $1 || substr(path, $2 + 1), updated_at = NOW() WHERE path LIKE $3",
        )
        .bind(dst)
        .bind(src_len)
        .bind(format!("{src_prefix}%"))
        .execute(&mut *tx)
        .await
        ?;

        let node = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path = $1")
            .bind(dst)
            .fetch_one(&mut *tx)
            .await?;

        tx.commit().await?;

        Ok(node)
    }

    /// Get metadata for a path.
    pub async fn stat(db: &Database, path: &FsPath) -> Result<FsStat, FsError> {
        let resolved = Self::resolve(db, path).await?;

        match resolved.state {
            ResolveState::Document | ResolveState::Folder => {
                let n = resolved.node.unwrap();
                Ok(FsStat {
                    path: n.path().clone(),
                    node_type: n.node_type(),
                    size: n.content().map(|c| c.len()),
                    created_at: *n.created_at(),
                    updated_at: *n.updated_at(),
                })
            }
            ResolveState::Virtual => {
                // Derive timestamps from earliest child
                let prefix = format!("{path}/%");
                let row: Option<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
                    "SELECT MIN(created_at), MAX(updated_at) FROM fs_node WHERE path LIKE $1",
                )
                .bind(&prefix)
                .fetch_optional(&**db)
                .await?;

                let (created_at, updated_at) = row.unwrap_or((Utc::now(), Utc::now()));
                Ok(FsStat {
                    path: path.clone(),
                    node_type: FsNodeType::Folder,
                    size: None,
                    created_at,
                    updated_at,
                })
            }
            ResolveState::Nothing => Err(FsError::NotFound(path.to_string())),
        }
    }

    /// Export all nodes.
    pub async fn dump(db: &Database) -> Result<Vec<FsNode>, FsError> {
        Ok(
            sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node ORDER BY path")
                .fetch_all(&**db)
                .await?,
        )
    }

    /// Replace the tag set on a node. Every tag is validated against
    /// `tag_definition` — unknown names are rejected. Duplicates in the
    /// input are collapsed.
    pub async fn set_tags(db: &Database, id: Uuid, raw_tags: &[String]) -> Result<FsNode, FsError> {
        let validated = tags::validate(raw_tags, db).await?;
        let names: Vec<String> = validated.into_iter().map(|t| t.into_inner()).collect();

        let node =
            sqlx::query_as::<_, FsNode>("UPDATE fs_node SET tags = $1 WHERE id = $2 RETURNING *")
                .bind(&names)
                .bind(id)
                .fetch_optional(&**db)
                .await?;

        node.ok_or_else(|| FsError::NotFound(format!("node {id} not found")))
    }

    /// Find documents whose tag set overlaps any of the given tag names.
    /// Tag names are not validated here — callers should validate first if
    /// rejecting unknown tags matters for the UX.
    pub async fn find_by_tags(db: &Database, tags: &[&str]) -> Result<Vec<FsNode>, FsError> {
        if tags.is_empty() {
            return Ok(Vec::new());
        }
        let owned: Vec<String> = tags.iter().map(|s| s.to_string()).collect();
        Ok(
            sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE tags && $1 ORDER BY path")
                .bind(&owned)
                .fetch_all(&**db)
                .await?,
        )
    }

    /// Find documents whose content contains a `ref:doc:<id>` pointing at
    /// the given node — i.e. "what links to this doc".
    ///
    /// Implementation uses an `ILIKE` scan over `fs_node.content`. This is
    /// the degraded path we ship first; a proper inverted edge table is the
    /// follow-up (see T-038 notes). Performance is acceptable for the
    /// demo-scale corpus (<10k docs); quadratic worst-case beyond that.
    pub async fn backlinks_to(db: &Database, id: Uuid) -> Result<Vec<FsNode>, FsError> {
        let needle = format!("%ref:doc:{id}%");
        Ok(sqlx::query_as::<_, FsNode>(
            "SELECT * FROM fs_node \
             WHERE type = 'document' \
               AND id <> $1 \
               AND content ILIKE $2 \
             ORDER BY path",
        )
        .bind(id)
        .bind(needle)
        .fetch_all(&**db)
        .await?)
    }
}

// --- Private: resolve usable within a transaction or bare pool ---

impl FsNode {
    async fn resolve_with<'e, E>(executor: E, path: &FsPath) -> Result<ResolveResult, FsError>
    where
        E: sqlx::Executor<'e, Database = sqlx::Postgres>,
    {
        let row = sqlx::query_as::<_, FsNode>("SELECT * FROM fs_node WHERE path = $1")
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

        // Can't reuse the executor (consumed), so check via a second path:
        // Caller must handle Virtual vs Nothing if needed.
        // For tx-internal use, we return Nothing and let the caller decide.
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
