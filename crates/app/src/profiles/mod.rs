use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, Row};
use uuid::Uuid;

use crate::db::Database;
use crate::fs::tags::TagDefinition;

/// A named, reusable bundle of tags owned by a user. Attached to an API key
/// (`api_keys.profile_id`) to define what that key write-stamps. Tags are
/// hydrated from the `profile_tag` junction.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Profile {
    id: Uuid,
    user_id: Uuid,
    name: String,
    description: Option<String>,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    // Hydrated from `profile_tag` — not a column. `skip` so FromRow ignores it.
    #[sqlx(skip)]
    tags: Vec<TagDefinition>,
}

impl Profile {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }

    pub fn tags(&self) -> &[TagDefinition] {
        &self.tags
    }

    /// Tag names (canonical strings), e.g. for write-stamping documents.
    pub fn tag_names(&self) -> Vec<String> {
        self.tags.iter().map(|t| t.name().to_string()).collect()
    }

    /// True if `tag_id` is in this profile's tag set (for UI pre-checking).
    pub fn has_tag(&self, tag_id: Uuid) -> bool {
        self.tags.iter().any(|t| t.id() == tag_id)
    }

    /// A profile's active tags, tolerating "no profile" — the hydration shape
    /// API keys need (a key's tags ARE its attached profile's tags).
    pub(crate) async fn tags_for(
        db: &Database,
        profile_id: Option<Uuid>,
    ) -> Result<Vec<TagDefinition>, sqlx::Error> {
        match profile_id {
            Some(id) => Self::load_tags(db, id).await,
            None => Ok(Vec::new()),
        }
    }

    /// Active tags only — archived tags stay linked (so unarchive restores
    /// them) but are excluded from hydration and write-stamping.
    async fn load_tags(db: &Database, profile_id: Uuid) -> Result<Vec<TagDefinition>, sqlx::Error> {
        sqlx::query_as::<_, TagDefinition>(
            "SELECT td.* FROM tag_definition td \
             JOIN profile_tag pt ON pt.tag_definition_id = td.id \
             WHERE pt.profile_id = $1 AND td.archived_at IS NULL \
             ORDER BY td.name",
        )
        .bind(profile_id)
        .fetch_all(&**db)
        .await
    }

    /// Active tags for many profiles in ONE query, grouped by profile id —
    /// list endpoints must not issue a round trip per row.
    pub(crate) async fn tags_by_profile(
        db: &Database,
        profile_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Vec<TagDefinition>>, sqlx::Error> {
        let mut grouped: HashMap<Uuid, Vec<TagDefinition>> = HashMap::new();
        if profile_ids.is_empty() {
            return Ok(grouped);
        }
        let rows = sqlx::query(
            "SELECT pt.profile_id AS grouping_profile_id, td.* \
             FROM tag_definition td \
             JOIN profile_tag pt ON pt.tag_definition_id = td.id \
             WHERE pt.profile_id = ANY($1) AND td.archived_at IS NULL \
             ORDER BY td.name",
        )
        .bind(profile_ids)
        .fetch_all(&**db)
        .await?;
        for row in rows {
            let profile_id: Uuid = row.try_get("grouping_profile_id")?;
            grouped
                .entry(profile_id)
                .or_default()
                .push(TagDefinition::from_row(&row)?);
        }
        Ok(grouped)
    }

    /// Create a profile under `user_id`.
    pub async fn create(
        user_id: Uuid,
        name: &str,
        description: Option<&str>,
        db: &Database,
    ) -> Result<Self, sqlx::Error> {
        let mut profile = sqlx::query_as::<_, Profile>(
            "INSERT INTO profile (user_id, name, description) \
             VALUES ($1, $2, $3) RETURNING *",
        )
        .bind(user_id)
        .bind(name)
        .bind(description)
        .fetch_one(&**db)
        .await?;
        profile.tags = Vec::new();
        Ok(profile)
    }

    /// List the user's active profiles (tags hydrated), ordered by name.
    pub async fn list(user_id: Uuid, db: &Database) -> Result<Vec<Self>, sqlx::Error> {
        let mut profiles = sqlx::query_as::<_, Profile>(
            "SELECT * FROM profile WHERE user_id = $1 AND archived_at IS NULL ORDER BY name",
        )
        .bind(user_id)
        .fetch_all(&**db)
        .await?;
        let ids: Vec<Uuid> = profiles.iter().map(|p| p.id).collect();
        let mut grouped = Self::tags_by_profile(db, &ids).await?;
        for p in &mut profiles {
            p.tags = grouped.remove(&p.id).unwrap_or_default();
        }
        Ok(profiles)
    }

    /// Look up a profile (tags hydrated) by id in the user's pack.
    pub async fn find_by_id(
        id: Uuid,
        user_id: Uuid,
        db: &Database,
    ) -> Result<Option<Self>, sqlx::Error> {
        let profile =
            sqlx::query_as::<_, Profile>("SELECT * FROM profile WHERE id = $1 AND user_id = $2")
                .bind(id)
                .bind(user_id)
                .fetch_optional(&**db)
                .await?;

        match profile {
            Some(mut p) => {
                p.tags = Self::load_tags(db, p.id).await?;
                Ok(Some(p))
            }
            None => Ok(None),
        }
    }

    /// Replace the profile's tag set with `tag_ids` (only the user's own tags
    /// are linked; unknown ids are ignored). Scoped to the owner.
    pub async fn set_tags(
        id: Uuid,
        tag_ids: &[Uuid],
        user_id: Uuid,
        db: &Database,
    ) -> Result<(), sqlx::Error> {
        let mut tx = db.begin().await?;

        // Ownership check.
        let owns: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM profile WHERE id = $1 AND user_id = $2)",
        )
        .bind(id)
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;
        if !owns {
            return Ok(());
        }

        sqlx::query("DELETE FROM profile_tag WHERE profile_id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if !tag_ids.is_empty() {
            sqlx::query(
                "INSERT INTO profile_tag (profile_id, tag_definition_id) \
                 SELECT $1, td.id FROM tag_definition td \
                 WHERE td.user_id = $2 AND td.id = ANY($3)",
            )
            .bind(id)
            .bind(user_id)
            .bind(tag_ids)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// Archive a profile (soft delete). It drops out of active listings; keys
    /// attached to it keep working until reassigned. Scoped to the owner.
    pub async fn archive(id: Uuid, user_id: Uuid, db: &Database) -> Result<(), sqlx::Error> {
        sqlx::query(
            "UPDATE profile SET archived_at = NOW() \
             WHERE id = $1 AND user_id = $2 AND archived_at IS NULL",
        )
        .bind(id)
        .bind(user_id)
        .execute(&**db)
        .await?;
        Ok(())
    }
}
