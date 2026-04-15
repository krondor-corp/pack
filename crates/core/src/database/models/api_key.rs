use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::database::models::User;
use crate::database::Database;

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
}

const SELECT_COLS: &str = "id, user_id, name, prefix, created_at, last_used_at, revoked_at";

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

    /// Mint a new key. Returns the row plus the raw token (shown to user once).
    pub async fn mint(
        db: &Database,
        user_id: Uuid,
        name: &str,
    ) -> Result<(Self, String), sqlx::Error> {
        let mut bytes = [0u8; TOKEN_RANDOM_BYTES];
        rand::rng().fill_bytes(&mut bytes);
        let body = URL_SAFE_NO_PAD.encode(bytes);
        let raw_token = format!("{TOKEN_PREFIX}{body}");
        let hash = Sha256::digest(raw_token.as_bytes()).to_vec();
        let prefix: String = raw_token.chars().take(DISPLAY_PREFIX_LEN).collect();

        let sql = format!(
            "INSERT INTO api_keys (user_id, name, token_hash, prefix) \
             VALUES ($1, $2, $3, $4) RETURNING {SELECT_COLS}"
        );
        let row = sqlx::query_as::<_, ApiKey>(&sql)
            .bind(user_id)
            .bind(name)
            .bind(&hash)
            .bind(&prefix)
            .fetch_one(&**db)
            .await?;

        Ok((row, raw_token))
    }

    /// Verify a raw bearer token. Returns the owning user if valid + not revoked.
    /// Updates `last_used_at` best-effort in a detached task.
    pub async fn verify(db: &Database, raw_token: &str) -> Result<Option<User>, sqlx::Error> {
        if !raw_token.starts_with(TOKEN_PREFIX) {
            return Ok(None);
        }
        let hash = Sha256::digest(raw_token.as_bytes()).to_vec();

        let row: Option<(Uuid, Uuid)> = sqlx::query_as(
            r#"
            SELECT id, user_id FROM api_keys
            WHERE token_hash = $1 AND revoked_at IS NULL
            "#,
        )
        .bind(&hash)
        .fetch_optional(&**db)
        .await?;

        let (key_id, user_id) = match row {
            Some(r) => r,
            None => return Ok(None),
        };

        let user = User::find_by_id(user_id, db).await?;

        // Fire-and-forget last_used_at update — don't block auth on the write.
        let db_clone = db.clone();
        tokio::spawn(async move {
            let res = sqlx::query("UPDATE api_keys SET last_used_at = NOW() WHERE id = $1")
                .bind(key_id)
                .execute(&*db_clone)
                .await;
            if let Err(e) = res {
                tracing::warn!(error = %e, "api_key last_used_at update failed");
            }
        });

        Ok(user)
    }

    pub async fn list_for_user(db: &Database, user_id: Uuid) -> Result<Vec<Self>, sqlx::Error> {
        let sql = format!(
            "SELECT {SELECT_COLS} FROM api_keys \
             WHERE user_id = $1 AND revoked_at IS NULL \
             ORDER BY created_at DESC"
        );
        sqlx::query_as::<_, ApiKey>(&sql)
            .bind(user_id)
            .fetch_all(&**db)
            .await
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
