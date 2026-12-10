//! Persistence for live-editing rooms: the document's text and its CRDT
//! state, written together.

use uuid::Uuid;

use crate::db::Database;
use crate::fs::FsError;

/// The stored CRDT state of a document, if it has ever been opened.
pub async fn load_state(db: &Database, fs_node_id: Uuid) -> Result<Option<Vec<u8>>, sqlx::Error> {
    sqlx::query_scalar("SELECT state FROM document_crdt_state WHERE fs_node_id = $1")
        .bind(fs_node_id)
        .fetch_optional(&**db)
        .await
}

/// Store a state only if none is stored yet. Two loaders racing on a
/// never-opened document must end up sharing one history: the first to store
/// wins and both then read it back.
pub async fn store_state_if_absent(
    db: &Database,
    fs_node_id: Uuid,
    state: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO document_crdt_state (fs_node_id, state) VALUES ($1, $2) \
         ON CONFLICT (fs_node_id) DO NOTHING",
    )
    .bind(fs_node_id)
    .bind(state)
    .execute(&**db)
    .await?;
    Ok(())
}

/// Store a state, replacing whatever is there.
pub async fn store_state<'e>(
    ex: impl sqlx::PgExecutor<'e>,
    fs_node_id: Uuid,
    state: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO document_crdt_state (fs_node_id, state) VALUES ($1, $2) \
         ON CONFLICT (fs_node_id) DO UPDATE SET state = EXCLUDED.state, updated_at = NOW()",
    )
    .bind(fs_node_id)
    .bind(state)
    .execute(ex)
    .await?;
    Ok(())
}

/// Write a room's text and CRDT state in one transaction, so the stored
/// state always describes the stored text. Refuses a locked document
/// (`Locked`) and a removed or missing one (`NotFound`).
pub async fn persist(
    db: &Database,
    fs_node_id: Uuid,
    content: Option<&str>,
    state: &[u8],
) -> Result<(), FsError> {
    let mut tx = db.begin().await?;

    let written = sqlx::query(
        "UPDATE fs_node SET content = $1 \
         WHERE id = $2 AND type = 'document' \
           AND locked_at IS NULL AND archived_at IS NULL",
    )
    .bind(content)
    .bind(fs_node_id)
    .execute(&mut *tx)
    .await?;

    if written.rows_affected() == 0 {
        let locked: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM fs_node \
             WHERE id = $1 AND locked_at IS NOT NULL AND archived_at IS NULL)",
        )
        .bind(fs_node_id)
        .fetch_one(&mut *tx)
        .await?;
        return Err(if locked {
            FsError::Locked(format!("node {fs_node_id}"))
        } else {
            FsError::NotFound(format!("node {fs_node_id} not found"))
        });
    }

    store_state(&mut *tx, fs_node_id, state).await?;
    tx.commit().await?;
    Ok(())
}
