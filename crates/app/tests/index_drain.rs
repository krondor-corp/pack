//! The indexer contract (`fs/index.rs`): what puts a document in a backlog,
//! what each step writes, and what a lost race leaves behind.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pack_app::ai_ml::{Ai, EmbedError, Embedder};
use pack_app::db::Database;
use pack_app::fs::index::{self, DrainConfig, Outcome};
use pack_app::fs::{Document, FsNode, FsPath};
use uuid::Uuid;

const U: Uuid = common::TEST_USER_ID;

/// Counts calls and can be switched to fail, so tests can tell "embedded
/// again" from "kept its vectors" and exercise the failure path.
struct FakeEmbedder {
    calls: AtomicUsize,
    chunks_embedded: AtomicUsize,
    fail: AtomicBool,
    retryable: AtomicBool,
}

impl FakeEmbedder {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            calls: AtomicUsize::new(0),
            chunks_embedded: AtomicUsize::new(0),
            fail: AtomicBool::new(false),
            retryable: AtomicBool::new(true),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl Embedder for FakeEmbedder {
    fn model(&self) -> &str {
        "fake-model"
    }

    async fn embed_document(&self, chunks: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err(if self.retryable.load(Ordering::SeqCst) {
                EmbedError::Api {
                    status: 503,
                    body: "unavailable".into(),
                }
            } else {
                EmbedError::Rejected {
                    status: 400,
                    body: "too large".into(),
                }
            });
        }
        self.chunks_embedded
            .fetch_add(chunks.len(), Ordering::SeqCst);
        Ok(chunks.iter().map(|_| vec![0.5_f32; 1024]).collect())
    }

    async fn embed_query(&self, _query: &str) -> Result<Vec<f32>, EmbedError> {
        Ok(vec![0.5_f32; 1024])
    }
}

/// No quiet period, so a document is picked up the moment it is written.
const NOW: DrainConfig = DrainConfig {
    quiet: Duration::ZERO,
    page_size: 50,
    max_pages: 20,
};

async fn setup() -> (Database, Arc<FakeEmbedder>, Ai) {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    let fake = FakeEmbedder::new();
    let ai = Ai::with_embedder(fake.clone());
    (db, fake, ai)
}

async fn write(db: &Database, path: &str, content: &str) -> Uuid {
    FsNode::write(db, &FsPath::new(path).unwrap(), Some(content), U)
        .await
        .unwrap()
        .id()
}

#[derive(sqlx::FromRow)]
struct Pointers {
    source_version: Option<String>,
    indexed_source_version: Option<String>,
    embedded_source_version: Option<String>,
    embed_error: Option<String>,
    embed_attempts: i32,
    has_retry: bool,
}

async fn pointers(db: &Database, id: Uuid) -> Pointers {
    sqlx::query_as(
        "SELECT source_version, indexed_source_version, embedded_source_version, \
                embed_error, embed_attempts, embed_retry_at IS NOT NULL AS has_retry \
         FROM fs_node WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&**db)
    .await
    .unwrap()
}

/// (live chunks, live chunks with a vector, archived chunks)
async fn chunk_counts(db: &Database, id: Uuid) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT \
             COUNT(*) FILTER (WHERE archived_at IS NULL), \
             COUNT(*) FILTER (WHERE archived_at IS NULL AND embedding IS NOT NULL), \
             COUNT(*) FILTER (WHERE archived_at IS NOT NULL) \
         FROM document_chunk WHERE source_fs_node_id = $1",
    )
    .bind(id)
    .fetch_one(&**db)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_new_document_is_pending_then_indexed_and_embedded() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "# Title\n\nSome body text.").await;

    let before = pointers(&db, id).await;
    assert!(before.source_version.is_some());
    assert_eq!(before.indexed_source_version, None);
    let stats = index::stats(&db, Some(U)).await.unwrap();
    assert_eq!((stats.documents, stats.text_pending), (1, 1));

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 1));

    let after = pointers(&db, id).await;
    assert_eq!(after.indexed_source_version, after.source_version);
    assert_eq!(after.embedded_source_version, after.source_version);
    let (live, embedded, archived) = chunk_counts(&db, id).await;
    assert!(live >= 1);
    assert_eq!(embedded, live);
    assert_eq!(archived, 0);

    let model: Option<String> = sqlx::query_scalar(
        "SELECT embedding_model FROM document_chunk WHERE fs_node_id = $1 LIMIT 1",
    )
    .bind(id)
    .fetch_one(&*db)
    .await
    .unwrap();
    assert_eq!(model.as_deref(), Some("fake-model"));

    let stats = index::stats(&db, Some(U)).await.unwrap();
    assert_eq!((stats.text_pending, stats.embedding_pending), (0, 0));
    assert_eq!(fake.calls(), 1);

    // Nothing left to do.
    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());
    assert_eq!(fake.calls(), 1);
}

#[tokio::test]
async fn an_edit_re_enters_the_backlog_and_replaces_the_generation() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "first version").await;
    index::drain(&db, &ai, NOW).await.unwrap();

    write(&db, "/a.md", "second version, different words").await;
    let p = pointers(&db, id).await;
    assert_ne!(p.indexed_source_version, p.source_version);

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 1));

    let (live, embedded, archived) = chunk_counts(&db, id).await;
    assert_eq!((live, embedded), (1, 1));
    assert_eq!(
        archived, 1,
        "the previous generation is archived, not deleted"
    );
    assert_eq!(fake.calls(), 2);
}

#[tokio::test]
async fn lock_and_move_do_not_re_index() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "stable content").await;
    index::drain(&db, &ai, NOW).await.unwrap();

    let doc = Document::read(&db, &FsPath::new("/a.md").unwrap(), U)
        .await
        .unwrap();
    let doc = doc.lock(&db).await.unwrap();
    doc.unlock(&db).await.unwrap();
    FsNode::mv(
        &db,
        &FsPath::new("/a.md").unwrap(),
        &FsPath::new("/b.md").unwrap(),
        U,
    )
    .await
    .unwrap();

    let stats = index::stats(&db, Some(U)).await.unwrap();
    assert_eq!((stats.text_pending, stats.embedding_pending), (0, 0));
    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());
    assert_eq!(fake.calls(), 1);
    assert_eq!(chunk_counts(&db, id).await.2, 0);
}

#[tokio::test]
async fn an_empty_document_leaves_both_backlogs_without_a_provider_call() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "something").await;
    index::drain(&db, &ai, NOW).await.unwrap();

    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), None, U)
        .await
        .unwrap();
    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 0));

    let p = pointers(&db, id).await;
    assert_eq!(p.indexed_source_version, p.source_version);
    assert_eq!(p.embedded_source_version, p.source_version);
    let (live, _, archived) = chunk_counts(&db, id).await;
    assert_eq!((live, archived), (0, 1));
    assert_eq!(fake.calls(), 1);
    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());
}

#[tokio::test]
async fn text_lands_and_stays_when_embedding_fails_then_recovers() {
    let (db, fake, ai) = setup().await;
    fake.fail.store(true, Ordering::SeqCst);
    let id = write(&db, "/a.md", "searchable words").await;

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embed_failed), (1, 1));

    let p = pointers(&db, id).await;
    assert_eq!(p.indexed_source_version, p.source_version);
    assert_eq!(p.embedded_source_version, None);
    assert!(p.embed_error.is_some());
    assert_eq!(p.embed_attempts, 1);
    assert!(p.has_retry);
    let (live, embedded, _) = chunk_counts(&db, id).await;
    assert_eq!((live, embedded), (1, 0), "text is live without vectors");

    // Backing off: the next run does not call the provider again.
    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert!(summary.is_empty());
    assert_eq!(fake.calls(), 1);

    // Provider back, retry time reached.
    fake.fail.store(false, Ordering::SeqCst);
    sqlx::query("UPDATE fs_node SET embed_retry_at = NOW() - interval '1 second' WHERE id = $1")
        .bind(id)
        .execute(&*db)
        .await
        .unwrap();
    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!(summary.embedded, 1);
    let p = pointers(&db, id).await;
    assert_eq!(p.embedded_source_version, p.source_version);
    assert_eq!(
        (p.embed_error, p.embed_attempts, p.has_retry),
        (None, 0, false)
    );
    assert_eq!(chunk_counts(&db, id).await.1, 1);
}

#[tokio::test]
async fn a_rejected_document_waits_for_an_edit() {
    let (db, fake, ai) = setup().await;
    fake.fail.store(true, Ordering::SeqCst);
    fake.retryable.store(false, Ordering::SeqCst);
    let id = write(&db, "/a.md", "refused text").await;
    index::drain(&db, &ai, NOW).await.unwrap();

    // Never retried on its own, even long after.
    let waits_forever: bool =
        sqlx::query_scalar("SELECT embed_retry_at = 'infinity' FROM fs_node WHERE id = $1")
            .bind(id)
            .fetch_one(&*db)
            .await
            .unwrap();
    assert!(waits_forever);
    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());

    // An edit clears the failure and the document is tried again.
    fake.fail.store(false, Ordering::SeqCst);
    write(&db, "/a.md", "new text").await;
    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 1));
    assert_eq!(pointers(&db, id).await.embed_error, None);
}

#[tokio::test]
async fn a_text_step_that_loses_a_race_writes_nothing() {
    let (db, _fake, _ai) = setup().await;
    let id = write(&db, "/a.md", "as loaded").await;
    let loaded = index::load_text(&db, id).await.unwrap().unwrap();

    // An edit lands between the load and the commit.
    write(&db, "/a.md", "edited underneath").await;

    assert_eq!(
        index::index_text(&db, &loaded).await.unwrap(),
        Outcome::LostRace
    );
    let p = pointers(&db, id).await;
    assert_eq!(p.indexed_source_version, None, "the stamp did not land");
    assert_eq!(
        chunk_counts(&db, id).await,
        (0, 0, 0),
        "no chunks were written"
    );

    // Loaded fresh, the step goes through.
    let fresh = index::load_text(&db, id).await.unwrap().unwrap();
    assert_eq!(
        index::index_text(&db, &fresh).await.unwrap(),
        Outcome::Written
    );
}

#[tokio::test]
async fn vectors_for_a_replaced_generation_are_discarded() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "generation one").await;
    let text = index::load_text(&db, id).await.unwrap().unwrap();
    index::index_text(&db, &text).await.unwrap();
    let loaded = index::load_embedding(&db, id).await.unwrap().unwrap();

    // The document is edited and re-cut before the vectors come back.
    write(&db, "/a.md", "generation two").await;
    let text = index::load_text(&db, id).await.unwrap().unwrap();
    index::index_text(&db, &text).await.unwrap();

    assert_eq!(
        index::embed_generation(&db, &ai, &loaded).await.unwrap(),
        Outcome::LostRace
    );
    assert_eq!(
        fake.calls(),
        1,
        "a lost race costs at most one provider call"
    );
    let (live, embedded, _) = chunk_counts(&db, id).await;
    assert_eq!(
        (live, embedded),
        (1, 0),
        "the new generation has no stale vectors"
    );
}

#[tokio::test]
async fn an_edit_that_leaves_every_chunk_identical_keeps_its_vectors() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "# Heading\n\nbody").await;
    index::drain(&db, &ai, NOW).await.unwrap();
    let chunk_ids_before: Vec<Uuid> = live_chunk_ids(&db, id).await;

    // Trailing whitespace changes the content hash but not the chunks.
    write(&db, "/a.md", "# Heading\n\nbody\n\n\n").await;
    let p = pointers(&db, id).await;
    assert_ne!(p.indexed_source_version, p.source_version);

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 0));
    let p = pointers(&db, id).await;
    assert_eq!(p.embedded_source_version, p.source_version);
    assert_eq!(live_chunk_ids(&db, id).await, chunk_ids_before);
    assert_eq!(fake.calls(), 1, "no second provider call");
}

#[tokio::test]
async fn reverting_content_before_embedding_does_not_look_embedded() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "version A").await;
    index::drain(&db, &ai, NOW).await.unwrap();

    // A -> B is cut but not embedded, then the content goes back to A.
    fake.fail.store(true, Ordering::SeqCst);
    write(&db, "/a.md", "version B").await;
    index::drain(&db, &ai, NOW).await.unwrap();
    fake.fail.store(false, Ordering::SeqCst);
    write(&db, "/a.md", "version A").await;

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (1, 1));
    let (live, embedded, _) = chunk_counts(&db, id).await;
    assert_eq!((live, embedded), (1, 1));
}

#[tokio::test]
async fn the_quiet_period_holds_a_fresh_edit_back() {
    let (db, _fake, ai) = setup().await;
    write(&db, "/a.md", "just typed").await;

    let patient = DrainConfig {
        quiet: Duration::from_secs(3600),
        ..NOW
    };
    assert!(index::drain(&db, &ai, patient).await.unwrap().is_empty());
    assert_eq!(index::drain(&db, &ai, NOW).await.unwrap().indexed, 1);
}

#[tokio::test]
async fn folders_are_never_pending() {
    let (db, _fake, ai) = setup().await;
    FsNode::mkdir(&db, &FsPath::new("/folder").unwrap(), U)
        .await
        .unwrap();
    let stats = index::stats(&db, Some(U)).await.unwrap();
    assert_eq!(
        (stats.documents, stats.text_pending, stats.embedding_pending),
        (0, 0, 0)
    );
    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());
}

#[tokio::test]
async fn a_model_change_re_embeds_without_re_cutting() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "content").await;
    index::drain(&db, &ai, NOW).await.unwrap();
    let chunk_ids_before = live_chunk_ids(&db, id).await;

    assert_eq!(
        index::requeue_model_mismatch(&db, "fake-model")
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        index::requeue_model_mismatch(&db, "another-model")
            .await
            .unwrap(),
        1
    );

    let summary = index::drain(&db, &ai, NOW).await.unwrap();
    assert_eq!((summary.indexed, summary.embedded), (0, 1));
    assert_eq!(live_chunk_ids(&db, id).await, chunk_ids_before);
    assert_eq!(fake.calls(), 2);
}

#[tokio::test]
async fn indexing_does_not_move_updated_at() {
    let (db, _fake, ai) = setup().await;
    let id = write(&db, "/a.md", "content").await;
    let before: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM fs_node WHERE id = $1")
            .bind(id)
            .fetch_one(&*db)
            .await
            .unwrap();

    tokio::time::sleep(Duration::from_millis(20)).await;
    index::drain(&db, &ai, NOW).await.unwrap();

    let after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT updated_at FROM fs_node WHERE id = $1")
            .bind(id)
            .fetch_one(&*db)
            .await
            .unwrap();
    assert_eq!(before, after);
}

async fn live_chunk_ids(db: &Database, id: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT id FROM document_chunk \
         WHERE fs_node_id = $1 AND archived_at IS NULL ORDER BY position",
    )
    .bind(id)
    .fetch_all(&**db)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_removed_document_is_not_indexed() {
    let (db, fake, ai) = setup().await;
    let id = write(&db, "/a.md", "never indexed").await;
    FsNode::rm(&db, &FsPath::new("/a.md").unwrap(), &Default::default(), U)
        .await
        .unwrap();

    assert!(index::drain(&db, &ai, NOW).await.unwrap().is_empty());
    assert_eq!(fake.calls(), 0);
    assert_eq!(chunk_counts(&db, id).await, (0, 0, 0));
    assert_eq!(index::stats(&db, Some(U)).await.unwrap().documents, 0);
}
