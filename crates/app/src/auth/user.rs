use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use struct_patch::Patch;
use uuid::Uuid;

use crate::db::types::Email;
use crate::db::Database;

// TODO: workspace tenancy

#[derive(Debug, Clone, Serialize, sqlx::FromRow, Patch)]
#[patch(attribute(derive(Debug, Default, Deserialize)))]
pub struct User {
    #[patch(skip)]
    id: Uuid,
    #[patch(skip)]
    email: Email,
    name: String,
    // TODO: at some point this should be an enum of roles
    is_admin: bool,
    #[patch(skip)]
    approved_at: Option<DateTime<Utc>>,
    #[patch(skip)]
    created_at: DateTime<Utc>,
    #[patch(skip)]
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct UserListItem {
    id: Uuid,
    email: Email,
    name: String,
    is_admin: bool,
    approved_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<User> for UserListItem {
    fn from(u: User) -> Self {
        UserListItem {
            id: u.id,
            email: u.email,
            name: u.name,
            is_admin: u.is_admin,
            approved_at: u.approved_at,
            created_at: u.created_at,
            updated_at: u.updated_at,
        }
    }
}

impl UserListItem {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_admin(&self) -> bool {
        self.is_admin
    }

    pub fn is_approved(&self) -> bool {
        self.approved_at.is_some()
    }

    pub fn approved_at(&self) -> Option<&DateTime<Utc>> {
        self.approved_at.as_ref()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }
}

impl User {
    pub fn id(&self) -> Uuid {
        self.id
    }

    pub fn email(&self) -> &Email {
        &self.email
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn is_admin(&self) -> bool {
        self.is_admin
    }

    pub fn is_approved(&self) -> bool {
        self.approved_at.is_some()
    }

    pub fn approved_at(&self) -> Option<&DateTime<Utc>> {
        self.approved_at.as_ref()
    }

    pub fn created_at(&self) -> &DateTime<Utc> {
        &self.created_at
    }

    pub fn updated_at(&self) -> &DateTime<Utc> {
        &self.updated_at
    }

    pub async fn create(email: &Email, name: &str, db: &Database) -> Result<Self, sqlx::Error> {
        sqlx::query_as::<_, User>("INSERT INTO users (email, name) VALUES ($1, $2) RETURNING *")
            .bind(email)
            .bind(name)
            .fetch_one(&**db)
            .await
    }

    pub async fn patch(mut self, patch: UserPatch, db: &Database) -> Result<Self, sqlx::Error> {
        self.apply(patch);
        sqlx::query_as::<_, User>(
            r#"
            UPDATE users SET email = $1, name = $2, is_admin = $3, updated_at = NOW()
            WHERE id = $4
            RETURNING *
            "#,
        )
        .bind(&self.email)
        .bind(&self.name)
        .bind(self.is_admin)
        .bind(self.id)
        .fetch_one(&**db)
        .await
    }

    pub async fn find_by_email(email: &Email, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, User>("SELECT * FROM users WHERE email = $1")
            .bind(email)
            .fetch_optional(&**db)
            .await
    }

    pub async fn find_by_id(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&**db)
            .await
    }

    pub async fn list(db: &Database) -> Result<Vec<UserListItem>, sqlx::Error> {
        sqlx::query_as::<_, UserListItem>("SELECT * FROM users ORDER BY created_at DESC")
            .fetch_all(&**db)
            .await
    }

    pub async fn count(db: &Database) -> Result<i64, sqlx::Error> {
        let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
            .fetch_one(&**db)
            .await?;
        Ok(row.0)
    }

    pub async fn list_pending(db: &Database) -> Result<Vec<UserListItem>, sqlx::Error> {
        sqlx::query_as::<_, UserListItem>(
            "SELECT * FROM users WHERE approved_at IS NULL ORDER BY created_at ASC",
        )
        .fetch_all(&**db)
        .await
    }

    pub async fn approve(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, User>(
            "UPDATE users SET approved_at = NOW(), updated_at = NOW() \
             WHERE id = $1 RETURNING *",
        )
        .bind(id)
        .fetch_optional(&**db)
        .await
    }

    pub async fn unapprove(id: Uuid, db: &Database) -> Result<Option<Self>, sqlx::Error> {
        sqlx::query_as::<_, User>(
            "UPDATE users SET approved_at = NULL, updated_at = NOW() \
             WHERE id = $1 RETURNING *",
        )
        .bind(id)
        .fetch_optional(&**db)
        .await
    }
}
