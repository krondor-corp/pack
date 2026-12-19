use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::auth::User;
use crate::db::Database;
use crate::fs::tags::{Tag, TagDefinition};
use crate::profiles::Profile;

const TOKEN_PREFIX: &str = "pk_";
const TOKEN_RANDOM_BYTES: usize = 32;
const DISPLAY_PREFIX_LEN: usize = 11;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct ApiKey {
    id: Uuid,
    user_id: Uuid,
    name: String,
    prefix: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    /// Profile this key is attached to (`profile`); its tags are write-stamped.
    profile_id: Option<Uuid>,
    // Tags from the attached profile. Not a column — `skip` so FromRow ignores
    // it; hydrated from the attached profile (`Profile::tags_for`).
    #[sqlx(skip)]
    tags: Vec<TagDefinition>,
}

const SELECT_COLS: &str =
    "id, user_id, name, prefix, created_at, last_used_at, revoked_at, profile_id";

impl ApiKey {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn user_id(&self) -> Uuid {
        self.user_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn prefix(&self) -> &str {
        &self.prefix
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn last_used_at(&self) -> Option<&DateTime<Utc>> {
        self.last_used_at.as_ref()
    }

    pub fn revoked_at(&self) -> Option<&DateTime<Utc>> {
        self.revoked_at.as_ref()
    }

    /// The profile attached to this key, if any.
    pub fn profile_id(&self) -> Option<Uuid> {
        self.profile_id
    }

    /// Tags from the attached profile (hydrated).
    pub fn tags(&self) -> &[TagDefinition] {
        &self.tags
    }

    /// Just the tag names, e.g. for write-stamping documents.
    pub fn tag_names(&self) -> Vec<Tag> {
        self.tags.iter().map(|t| t.name().clone()).collect()
    }

    /// Mint a new key attached to `profile_id` (must belong to `user_id`; an
    /// unowned/unknown profile is dropped to NULL). Returns the row plus the
    /// raw token (shown once).
    pub async fn mint(
        db: &Database,
        user_id: Uuid,
        name: &str,
        profile_id: Option<Uuid>,
    ) -> Result<(Self, String), sqlx::Error> {
        let mut bytes = [0u8; TOKEN_RANDOM_BYTES];
        rand::rng().fill_bytes(&mut bytes);
        let body = URL_SAFE_NO_PAD.encode(bytes);
        let raw_token = format!("{TOKEN_PREFIX}{body}");
        let hash = Sha256::digest(raw_token.as_bytes()).to_vec();
        let prefix: String = raw_token.chars().take(DISPLAY_PREFIX_LEN).collect();

        // Only attach a profile the user owns.
        let valid_profile: Option<Uuid> = match profile_id {
            Some(pid) => {
                sqlx::query_scalar("SELECT id FROM profile WHERE id = $1 AND user_id = $2")
                    .bind(pid)
                    .bind(user_id)
                    .fetch_optional(&**db)
                    .await?
            }
            None => None,
        };

        let sql = format!(
            "INSERT INTO api_keys (user_id, name, token_hash, prefix, profile_id) \
             VALUES ($1, $2, $3, $4, $5) RETURNING {SELECT_COLS}"
        );
        let mut row = sqlx::query_as::<_, ApiKey>(&sql)
            .bind(user_id)
            .bind(name)
            .bind(&hash)
            .bind(&prefix)
            .bind(valid_profile)
            .fetch_one(&**db)
            .await?;

        row.tags = Profile::tags_for(db, row.profile_id).await?;
        Ok((row, raw_token))
    }

    /// Make sure a key with this exact token exists for `user_id`, with no
    /// profile. For the local dev seed only, which needs a token that is
    /// known ahead of time; every real key comes from [`ApiKey::mint`].
    /// Does nothing if the token is already there (revoked or not).
    pub async fn ensure(
        db: &Database,
        user_id: Uuid,
        name: &str,
        raw_token: &str,
    ) -> Result<(), sqlx::Error> {
        let hash = Sha256::digest(raw_token.as_bytes()).to_vec();
        let prefix: String = raw_token.chars().take(DISPLAY_PREFIX_LEN).collect();
        sqlx::query(
            "INSERT INTO api_keys (user_id, name, token_hash, prefix) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (token_hash) DO NOTHING",
        )
        .bind(user_id)
        .bind(name)
        .bind(&hash)
        .bind(&prefix)
        .execute(&**db)
        .await?;
        Ok(())
    }

    /// Verify a raw bearer token. Returns the owning user and the (tag-hydrated)
    /// key if valid + not revoked. Updates `last_used_at` best-effort.
    pub async fn verify(
        db: &Database,
        raw_token: &str,
    ) -> Result<Option<(User, Self)>, sqlx::Error> {
        if !raw_token.starts_with(TOKEN_PREFIX) {
            return Ok(None);
        }
        let hash = Sha256::digest(raw_token.as_bytes()).to_vec();

        let sql = format!(
            "SELECT {SELECT_COLS} FROM api_keys \
             WHERE token_hash = $1 AND revoked_at IS NULL"
        );
        let mut key = match sqlx::query_as::<_, ApiKey>(&sql)
            .bind(&hash)
            .fetch_optional(&**db)
            .await?
        {
            Some(k) => k,
            None => return Ok(None),
        };

        let user = match User::find_by_id(key.user_id, db).await? {
            Some(u) => u,
            None => return Ok(None),
        };

        key.tags = Profile::tags_for(db, key.profile_id).await?;

        // Fire-and-forget last_used_at update — don't block auth on the write.
        let db_clone = db.clone();
        let key_id = key.id;
        tokio::spawn(async move {
            let res = sqlx::query("UPDATE api_keys SET last_used_at = NOW() WHERE id = $1")
                .bind(key_id)
                .execute(&*db_clone)
                .await;
            if let Err(e) = res {
                tracing::warn!(error = %e, "api_key last_used_at update failed");
            }
        });

        Ok(Some((user, key)))
    }

    pub async fn list_for_user(db: &Database, user_id: Uuid) -> Result<Vec<Self>, sqlx::Error> {
        let sql = format!(
            "SELECT {SELECT_COLS} FROM api_keys \
             WHERE user_id = $1 AND revoked_at IS NULL \
             ORDER BY created_at DESC"
        );
        let mut keys = sqlx::query_as::<_, ApiKey>(&sql)
            .bind(user_id)
            .fetch_all(&**db)
            .await?;
        // One grouped query for every referenced profile — not one per key.
        let mut profile_ids: Vec<Uuid> = keys.iter().filter_map(|k| k.profile_id).collect();
        profile_ids.sort();
        profile_ids.dedup();
        let grouped = Profile::tags_by_profile(db, &profile_ids).await?;
        for key in &mut keys {
            key.tags = key
                .profile_id
                .and_then(|pid| grouped.get(&pid).cloned())
                .unwrap_or_default();
        }
        Ok(keys)
    }

    pub async fn revoke(db: &Database, id: Uuid, user_id: Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            UPDATE api_keys SET revoked_at = NOW()
            WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL
            "#,
        )
        .bind(id)
        .bind(user_id)
        .execute(&**db)
        .await?;
        Ok(())
    }
}
