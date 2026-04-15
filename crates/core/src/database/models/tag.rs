use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;

/// A row in the `tag_definition` registry.
///
/// Every tag is user-defined. There are no built-in tags. Tags are never
/// hard-deleted — `archive`/`unarchive` toggle `archived_at`, and active
/// queries filter archived rows by default.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct TagDefinition {
    id: Uuid,
    name: String,
    color: String,
    description: Option<String>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl TagDefinition {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn color(&self) -> &str {
        &self.color
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn archived_at(&self) -> Option<&DateTime<Utc>> {
        self.archived_at.as_ref()
    }

    pub fn is_archived(&self) -> bool {
        self.archived_at.is_some()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }

    /// Register a new tag. Users are the sole creators of tags.
    pub async fn create(
        name: &str,
        color: &str,
        description: Option<&str>,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "INSERT INTO tag_definition (name, color, description)
             VALUES ($1, $2, $3) RETURNING *",
        )
        .bind(name)
        .bind(color)
        .bind(description)
        .fetch_one(&**db)
        .await
    }

    /// Update an existing tag. Name changes require external cascade —
    /// callers are responsible for rewriting any `fs_node.tags` entries
    /// that reference the old name.
    pub async fn update(
        id: Uuid,
        name: &str,
        color: &str,
        description: Option<&str>,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition
             SET name = $1, color = $2, description = $3
             WHERE id = $4
             RETURNING *",
        )
        .bind(name)
        .bind(color)
        .bind(description)
        .bind(id)
        .fetch_one(&**db)
        .await
    }

    /// Archive a tag. Sets `archived_at = NOW()` and frees the name for
    /// re-creation (the partial unique index only covers active rows).
    pub async fn archive(id: Uuid, db: &Database) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition SET archived_at = NOW()
             WHERE id = $1 AND archived_at IS NULL
             RETURNING *",
        )
        .bind(id)
        .fetch_one(&**db)
        .await
    }

    /// Unarchive a tag. Fails if another active row already holds the name.
    pub async fn unarchive(id: Uuid, db: &Database) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition SET archived_at = NULL
             WHERE id = $1 AND archived_at IS NOT NULL
             RETURNING *",
        )
        .bind(id)
        .fetch_one(&**db)
        .await
    }

    /// List active tags, ordered by name.
    pub async fn list(db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition WHERE archived_at IS NULL ORDER BY name",
        )
        .fetch_all(&**db)
        .await
    }

    /// List every tag — active and archived. For admin views only.
    pub async fn list_including_archived(db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition ORDER BY archived_at NULLS FIRST, name",
        )
        .fetch_all(&**db)
        .await
    }

    /// Look up a single active tag by name.
    pub async fn find(name: &str, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition WHERE name = $1 AND archived_at IS NULL",
        )
        .bind(name)
        .fetch_optional(&**db)
        .await
    }

    /// Look up a tag by id, including archived rows.
    pub async fn find_by_id(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>("SELECT * FROM tag_definition WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await
    }

    /// Return the subset of `names` that map to active (non-archived) rows.
    pub async fn exists_batch(
        names: &[&str],
        db: &Database,
    ) -> Result<HashSet<String>, sqlx::Error> {
        if names.is_empty() {
            return Ok(HashSet::new());
        }
        let owned: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM tag_definition
             WHERE name = ANY($1) AND archived_at IS NULL",
        )
        .bind(&owned)
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(n,)| n).collect())
    }
}
