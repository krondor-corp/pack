use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

use crate::database::Database;

/// A row in the `tag_definition` registry, owned by a user.
///
/// Every tag is user-defined and scoped to the owning user's pack — two
/// users may each have an active `reading` tag without collision. There
/// are no built-in tags. Tags are never hard-deleted: `archive`/`unarchive`
/// toggle `archived_at`, and active queries filter archived rows by default.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct TagDefinition {
    id: Uuid,
    user_id: Uuid,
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

    pub fn user_id(&self) -> Uuid {
        self.user_id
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

    /// The namespace (facet) this tag belongs to — the `name` prefix before the
    /// first `:`. `None` for a loose tag (no colon). Derived, not stored.
    pub fn namespace(&self) -> Option<&str> {
        self.name.split_once(':').map(|(prefix, _)| prefix)
    }

    /// True if this tag belongs to the given namespace (for UI grouping).
    pub fn in_namespace(&self, namespace: &str) -> bool {
        self.namespace() == Some(namespace)
    }

    /// True if this tag has no namespace (loose — no `:` in the name).
    pub fn is_loose(&self) -> bool {
        !self.name.contains(':')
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

    /// Register a new tag under `user_id`. If `name` is `namespace:value`, the
    /// namespace is simply the prefix — there's no separate row to create.
    pub async fn create(
        name: &str,
        color: &str,
        description: Option<&str>,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "INSERT INTO tag_definition (user_id, name, color, description)
             VALUES ($1, $2, $3, $4) RETURNING *",
        )
        .bind(user_id)
        .bind(name)
        .bind(color)
        .bind(description)
        .fetch_one(&**db)
        .await
    }

    /// Distinct active namespace names (tag-name prefixes), ordered. Derived
    /// from `name` — namespaces aren't stored.
    pub async fn namespaces(user_id: Uuid, db: &Database) -> Result<Vec<String>, sqlx::Error> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT DISTINCT split_part(name, ':', 1) AS ns FROM tag_definition \
             WHERE user_id = $1 AND archived_at IS NULL AND position(':' IN name) > 0 \
             ORDER BY ns",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(n,)| n).collect())
    }

    /// Rename a namespace by rewriting the `prefix:` of every active tag in it
    /// (`old:* → new:*`) in one statement. Tags are referenced by id through
    /// `fs_node_tag`/`profile_tag` and the doc view joins names live, so the
    /// rename flows to documents + search automatically. Scoped to the owner.
    pub async fn rename_namespace(
        user_id: Uuid,
        old: &str,
        new: &str,
        db: &Database,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE tag_definition \
             SET name = $1 || substring(name FROM position(':' IN name)), updated_at = NOW() \
             WHERE user_id = $2 AND archived_at IS NULL \
               AND split_part(name, ':', 1) = $3 AND position(':' IN name) > 0",
        )
        .bind(new)
        .bind(user_id)
        .bind(old)
        .execute(&**db)
        .await?;
        Ok(())
    }

    /// Archive every active tag in a namespace (the namespace then "disappears"
    /// since it has no active tags). Scoped to the owner.
    pub async fn archive_namespace(
        user_id: Uuid,
        namespace: &str,
        db: &Database,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE tag_definition SET archived_at = NOW() \
             WHERE user_id = $1 AND archived_at IS NULL \
               AND split_part(name, ':', 1) = $2 AND position(':' IN name) > 0",
        )
        .bind(user_id)
        .bind(namespace)
        .execute(&**db)
        .await?;
        Ok(())
    }

    /// Update an existing tag. Only the owner's row is affected. Returns
    /// `Ok(None)` if no active row for `(user_id, id)` exists. Name changes
    /// propagate automatically — `fs_node`/`api_key` reference the tag by id
    /// through junction tables and resolve names live, so there is nothing to
    /// cascade.
    pub async fn update(
        id: Uuid,
        name: &str,
        color: &str,
        description: Option<&str>,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition
             SET name = $1, color = $2, description = $3
             WHERE id = $4 AND user_id = $5
             RETURNING *",
        )
        .bind(name)
        .bind(color)
        .bind(description)
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await
    }

    /// Archive a tag. Scoped to the owner.
    pub async fn archive(
        id: Uuid,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition SET archived_at = NOW()
             WHERE id = $1 AND user_id = $2 AND archived_at IS NULL
             RETURNING *",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await
    }

    /// Unarchive a tag. Scoped to the owner; fails if another active row
    /// already holds the name in the same pack.
    pub async fn unarchive(
        id: Uuid,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "UPDATE tag_definition SET archived_at = NULL
             WHERE id = $1 AND user_id = $2 AND archived_at IS NOT NULL
             RETURNING *",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await
    }

    /// List the user's active tags, ordered by name.
    pub async fn list(user_id: Uuid, db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition \
             WHERE user_id = $1 AND archived_at IS NULL \
             ORDER BY name",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await
    }

    /// List every tag in the user's pack — active and archived.
    pub async fn list_including_archived(
        user_id: Uuid,
        db: &Database,
    ) -> Result<Vec<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition \
             WHERE user_id = $1 \
             ORDER BY archived_at NULLS FIRST, name",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await
    }

    /// Look up a single active tag by name in the user's pack.
    pub async fn find(
        name: &str,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition \
             WHERE user_id = $1 AND name = $2 AND archived_at IS NULL",
        )
        .bind(user_id)
        .bind(name)
        .fetch_optional(&**db)
        .await
    }

    /// Look up a tag by id in the user's pack, including archived rows.
    /// Cross-user id lookups return `None`.
    pub async fn find_by_id(
        id: Uuid,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT * FROM tag_definition WHERE id = $1 AND user_id = $2",
        )
        .bind(id)
        .bind(user_id)
        .fetch_optional(&**db)
        .await
    }

    /// Return the subset of `names` that map to active rows in the user's pack.
    pub async fn exists_batch(
        names: &[&str],
        user_id: Uuid,
        db: &Database,
    ) -> Result<HashSet<String>, sqlx::Error> {
        if names.is_empty() {
            return Ok(HashSet::new());
        }
        let owned: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM tag_definition \
             WHERE user_id = $1 AND name = ANY($2) AND archived_at IS NULL",
        )
        .bind(user_id)
        .bind(&owned)
        .fetch_all(&**db)
        .await?;
        Ok(rows.into_iter().map(|(n,)| n).collect())
    }
}
