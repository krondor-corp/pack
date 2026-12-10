mod common;

use chrono::{Duration, Utc};
use common::TEST_USER_ID as U;
use pack_app::fs::document::DocumentChunk;
use pack_app::fs::FsNode;
use pack_app::fs::FsPath;

async fn db() -> pack_app::db::Database {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    db
}

/// Chunks are orphaned (fs_node_id NULL) only when a node row is really
/// deleted, as when its owner is. `FsNode::rm` archives and keeps the row.
async fn hard_delete(db: &pack_app::db::Database, path: &str) {
    sqlx::query(
        "UPDATE document_chunk SET archived_at = NOW() \
         WHERE archived_at IS NULL \
           AND fs_node_id = (SELECT id FROM fs_node WHERE path = $1)",
    )
    .bind(path)
    .execute(&**db)
    .await
    .unwrap();
    sqlx::query("DELETE FROM fs_node WHERE path = $1")
        .bind(path)
        .execute(&**db)
        .await
        .unwrap();
}

async fn insert_chunk_at(
    db: &pack_app::db::Database,
    fs_node_id: uuid::Uuid,
    archived_at: Option<chrono::DateTime<Utc>>,
) {
    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, archived_at) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector, $2)",
    )
    .bind(fs_node_id)
    .bind(archived_at)
    .execute(&**db)
    .await
    .unwrap();
}

#[tokio::test]
async fn sweep_archived_deletes_old_only() {
    let db = db().await;
    let node = FsNode::write(&db, &FsPath::new("/s.md").unwrap(), Some("x"), U)
        .await
        .unwrap();
    let id = node.id();

    let now = Utc::now();
    insert_chunk_at(&db, id, Some(now - Duration::days(30))).await;
    insert_chunk_at(&db, id, Some(now - Duration::days(1))).await;
    insert_chunk_at(&db, id, None).await;

    let cutoff = now - Duration::days(7);
    let removed = DocumentChunk::sweep_archived(&db, cutoff).await.unwrap();
    assert_eq!(removed, 1);

    let remaining: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_chunk WHERE source_fs_node_id = $1")
            .bind(id)
            .fetch_one(&*db)
            .await
            .unwrap();
    assert_eq!(remaining, 2, "one recent archive + one live chunk remain");
}

#[tokio::test]
async fn sweep_archived_with_empty_table() {
    let db = db().await;
    let removed = DocumentChunk::sweep_archived(&db, Utc::now())
        .await
        .unwrap();
    assert_eq!(removed, 0);
}

#[tokio::test]
async fn sweep_orphaned_deletes_only_detached_rows() {
    let db = db().await;
    let kept = FsNode::write(&db, &FsPath::new("/k.md").unwrap(), Some("x"), U)
        .await
        .unwrap();
    let gone = FsNode::write(&db, &FsPath::new("/g.md").unwrap(), Some("y"), U)
        .await
        .unwrap();
    let kept_id = kept.id();
    let gone_id = gone.id();

    let now = Utc::now();
    // kept: one archived 30d ago (still attached)
    insert_chunk_at(&db, kept_id, Some(now - Duration::days(30))).await;
    // gone: one archived 2d ago — will become orphaned when /g.md is rm'd
    insert_chunk_at(&db, gone_id, Some(now - Duration::days(2))).await;
    // gone: one archived 10m ago — orphan but fresher than cutoff
    insert_chunk_at(&db, gone_id, Some(now - Duration::minutes(10))).await;

    hard_delete(&db, "/g.md").await;

    let cutoff = now - Duration::hours(24);
    let removed = DocumentChunk::sweep_orphaned(&db, cutoff).await.unwrap();
    assert_eq!(removed, 1, "only the 2d-old orphan is removed");

    let counts = DocumentChunk::count(&db).await.unwrap();
    assert_eq!(counts.archived, 1, "kept's archived row untouched");
    assert_eq!(counts.orphaned, 1, "fresh orphan still present");
}

#[tokio::test]
async fn prune_fs_node_history_keeps_most_recent_generations() {
    let db = db().await;
    let node = FsNode::write(&db, &FsPath::new("/h.md").unwrap(), Some("x"), U)
        .await
        .unwrap();
    let other = FsNode::write(&db, &FsPath::new("/o.md").unwrap(), Some("y"), U)
        .await
        .unwrap();
    let node_id = node.id();
    let other_id = other.id();

    let now = Utc::now();
    // Seven archive generations for node: 1m, 2m, 3m, ..., 7m old.
    // Each generation = two chunks sharing the same archived_at.
    for gen_age_min in 1..=7 {
        let ts = now - Duration::minutes(gen_age_min);
        insert_chunk_at(&db, node_id, Some(ts)).await;
        insert_chunk_at(&db, node_id, Some(ts)).await;
    }
    // Live row and an unrelated node's two-gen history — neither should be touched.
    insert_chunk_at(&db, node_id, None).await;
    insert_chunk_at(&db, other_id, Some(now - Duration::minutes(1))).await;
    insert_chunk_at(&db, other_id, Some(now - Duration::minutes(2))).await;

    // Keep 3 generations per node. node had 7; 4 gens × 2 chunks = 8 rows pruned.
    let removed = DocumentChunk::prune_fs_node_history(&db, 3).await.unwrap();
    assert_eq!(removed, 8);

    let node_archived: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM document_chunk \
         WHERE fs_node_id = $1 AND archived_at IS NOT NULL",
    )
    .bind(node_id)
    .fetch_one(&*db)
    .await
    .unwrap();
    assert_eq!(node_archived, 6, "3 newest gens × 2 chunks each");

    let other_archived: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM document_chunk \
         WHERE fs_node_id = $1 AND archived_at IS NOT NULL",
    )
    .bind(other_id)
    .fetch_one(&*db)
    .await
    .unwrap();
    assert_eq!(other_archived, 2, "unrelated node untouched");

    let live: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_chunk WHERE archived_at IS NULL")
            .fetch_one(&*db)
            .await
            .unwrap();
    assert_eq!(live, 1, "live chunk untouched");
}

#[tokio::test]
async fn prune_fs_node_history_ignores_orphans() {
    let db = db().await;
    let node = FsNode::write(&db, &FsPath::new("/p.md").unwrap(), Some("x"), U)
        .await
        .unwrap();
    let node_id = node.id();

    let now = Utc::now();
    insert_chunk_at(&db, node_id, Some(now - Duration::minutes(1))).await;
    insert_chunk_at(&db, node_id, Some(now - Duration::minutes(2))).await;

    // Hard-delete the node → its chunks become orphans (fs_node_id NULL).
    hard_delete(&db, "/p.md").await;

    let removed = DocumentChunk::prune_fs_node_history(&db, 1).await.unwrap();
    assert_eq!(removed, 0, "orphans are not touched by history prune");

    let counts = DocumentChunk::count(&db).await.unwrap();
    assert_eq!(counts.orphaned, 2);
}

#[tokio::test]
async fn count_reports_live_archived_orphaned() {
    let db = db().await;
    let a = FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("x"), U)
        .await
        .unwrap();
    let b = FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("y"), U)
        .await
        .unwrap();
    let a_id = a.id();
    let b_id = b.id();

    // a: one live, one archived
    insert_chunk_at(&db, a_id, None).await;
    insert_chunk_at(&db, a_id, Some(Utc::now() - Duration::hours(1))).await;

    // b: one live — will be orphaned by deleting b
    insert_chunk_at(&db, b_id, None).await;

    let before = DocumentChunk::count(&db).await.unwrap();
    assert_eq!(before.live, 2);
    assert_eq!(before.archived, 1);
    assert_eq!(before.orphaned, 0);

    hard_delete(&db, "/b.md").await;

    let after = DocumentChunk::count(&db).await.unwrap();
    assert_eq!(after.live, 1, "a's live chunk remains");
    assert_eq!(after.archived, 1, "a's archived chunk remains");
    assert_eq!(
        after.orphaned, 1,
        "b's chunk is now orphaned (archived + fs_node NULL)"
    );
}
