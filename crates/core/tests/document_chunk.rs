mod common;

use chrono::{Duration, Utc};
use pack_core::database::models::{document_chunk, FsNode, RmOptions};
use pack_core::database::types::FsPath;

async fn db() -> pack_core::database::Database {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    db
}

async fn insert_chunk_at(
    db: &pack_core::database::Database,
    fs_node_id: uuid::Uuid,
    archived_at: Option<chrono::DateTime<Utc>>,
) {
    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, content_hash, archived_at) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector, \
                 digest(E'\\x1F' || 'c', 'sha256'), $2)",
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
    let node = FsNode::write(&db, &FsPath::new("/s.md").unwrap(), Some("x"))
        .await
        .unwrap();
    let id = node.id();

    let now = Utc::now();
    insert_chunk_at(&db, id, Some(now - Duration::days(30))).await;
    insert_chunk_at(&db, id, Some(now - Duration::days(1))).await;
    insert_chunk_at(&db, id, None).await;

    let cutoff = now - Duration::days(7);
    let removed = document_chunk::sweep_archived(&db, cutoff).await.unwrap();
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
    let removed = document_chunk::sweep_archived(&db, Utc::now())
        .await
        .unwrap();
    assert_eq!(removed, 0);
}

#[tokio::test]
async fn sweep_orphaned_deletes_only_detached_rows() {
    let db = db().await;
    let kept = FsNode::write(&db, &FsPath::new("/k.md").unwrap(), Some("x"))
        .await
        .unwrap();
    let gone = FsNode::write(&db, &FsPath::new("/g.md").unwrap(), Some("y"))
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

    FsNode::rm(&db, &FsPath::new("/g.md").unwrap(), &RmOptions::default())
        .await
        .unwrap();

    let cutoff = now - Duration::hours(24);
    let removed = document_chunk::sweep_orphaned(&db, cutoff).await.unwrap();
    assert_eq!(removed, 1, "only the 2d-old orphan is removed");

    let counts = document_chunk::count(&db).await.unwrap();
    assert_eq!(counts.archived, 1, "kept's archived row untouched");
    assert_eq!(counts.orphaned, 1, "fresh orphan still present");
}

#[tokio::test]
async fn count_reports_live_archived_orphaned() {
    let db = db().await;
    let a = FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("x"))
        .await
        .unwrap();
    let b = FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("y"))
        .await
        .unwrap();
    let a_id = a.id();
    let b_id = b.id();

    // a: one live, one archived
    insert_chunk_at(&db, a_id, None).await;
    insert_chunk_at(&db, a_id, Some(Utc::now() - Duration::hours(1))).await;

    // b: one live — will be orphaned by deleting b
    insert_chunk_at(&db, b_id, None).await;

    let before = document_chunk::count(&db).await.unwrap();
    assert_eq!(before.live, 2);
    assert_eq!(before.archived, 1);
    assert_eq!(before.orphaned, 0);

    FsNode::rm(&db, &FsPath::new("/b.md").unwrap(), &RmOptions::default())
        .await
        .unwrap();

    let after = document_chunk::count(&db).await.unwrap();
    assert_eq!(after.live, 1, "a's live chunk remains");
    assert_eq!(after.archived, 1, "a's archived chunk remains");
    assert_eq!(
        after.orphaned, 1,
        "b's chunk is now orphaned (archived + fs_node NULL)"
    );
}
