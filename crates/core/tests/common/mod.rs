use pack_core::database::Database;
use uuid::{uuid, Uuid};

/// Fixed test user id — seeded on every `setup_db()` so fs_node/tag_definition
/// inserts have a valid FK target. Tests that need two distinct users can
/// insert their own row via `insert_user`.
pub const TEST_USER_ID: Uuid = uuid!("11111111-1111-1111-1111-111111111111");

/// Connect to the dev database, run migrations, and ensure the default
/// test user exists.
pub async fn setup_db() -> Database {
    let url =
        std::env::var("DATABASE_URL").expect("DATABASE_URL must be set for integration tests");
    let db = Database::connect(&url).await.expect("failed to connect");
    db.migrate().await.expect("failed to migrate");
    insert_user(&db, TEST_USER_ID, "test@example.com").await;
    db
}

/// Ensure a user row with the given id/email exists. Idempotent.
pub async fn insert_user(db: &Database, id: Uuid, email: &str) {
    sqlx::query(
        "INSERT INTO users (id, email, name, is_admin) VALUES ($1, $2, 'test', FALSE) \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(id)
    .bind(email)
    .execute(&**db)
    .await
    .expect("failed to seed test user");
}

/// Clear all fs_node rows for test isolation.
/// Tests run serially (--test-threads=1) so this is safe.
pub async fn clear_fs_nodes(db: &Database) {
    // document_chunk has ON DELETE SET NULL so archived chunks outlive their
    // fs_node. Tests that want a clean slate need both tables cleared.
    sqlx::query("DELETE FROM document_chunk")
        .execute(&**db)
        .await
        .expect("failed to clear document_chunk");
    sqlx::query("DELETE FROM fs_node")
        .execute(&**db)
        .await
        .expect("failed to clear fs_node");
}
