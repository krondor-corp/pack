use pack_core::database::Database;

/// Connect to the dev database and run migrations.
/// Uses DATABASE_URL from the environment (same as the dev server).
pub async fn setup_db() -> Database {
    let url =
        std::env::var("DATABASE_URL").expect("DATABASE_URL must be set for integration tests");
    let db = Database::connect(&url).await.expect("failed to connect");
    db.migrate().await.expect("failed to migrate");
    db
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
