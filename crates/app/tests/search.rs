//! The two search entry points (`fs/search.rs`) against a real index:
//! `search_chunks` ranks passages, `search_documents` ranks documents.

mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use pack_app::ai_ml::{Ai, EmbedError, Embedder};
use pack_app::db::Database;
use pack_app::fs::index::{self, DrainConfig};
use pack_app::fs::search::{search_chunks, search_documents};
use pack_app::fs::{FsNode, FsPath, RmOptions};
use uuid::{uuid, Uuid};

const U: Uuid = common::TEST_USER_ID;
const OTHER: Uuid = uuid!("22222222-2222-2222-2222-222222222222");

/// Every text gets the same vector, so the vector source says nothing about
/// rank; with `queries_fail` the query cannot be embedded at all and the
/// search has to stand on its lexical half.
struct FakeEmbedder {
    queries_fail: AtomicBool,
}

#[async_trait::async_trait]
impl Embedder for FakeEmbedder {
    fn model(&self) -> &str {
        "fake-model"
    }

    async fn embed_document(&self, chunks: &[String]) -> Result<Vec<Vec<f32>>, EmbedError> {
        Ok(chunks.iter().map(|_| vec![0.5_f32; 1024]).collect())
    }

    async fn embed_query(&self, _query: &str) -> Result<Vec<f32>, EmbedError> {
        if self.queries_fail.load(Ordering::SeqCst) {
            return Err(EmbedError::Api {
                status: 503,
                body: "unavailable".into(),
            });
        }
        Ok(vec![0.5_f32; 1024])
    }
}

const NOW: DrainConfig = DrainConfig {
    quiet: Duration::ZERO,
    page_size: 50,
    max_pages: 20,
};

/// A clean database and an embedder whose queries fail (lexical only).
async fn setup() -> (Database, Arc<FakeEmbedder>, Ai) {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    common::insert_user(&db, OTHER, "other@example.com").await;
    let fake = Arc::new(FakeEmbedder {
        queries_fail: AtomicBool::new(true),
    });
    let ai = Ai::with_embedder(fake.clone());
    (db, fake, ai)
}

async fn write(db: &Database, user: Uuid, path: &str, content: &str) -> Uuid {
    FsNode::write(db, &FsPath::new(path).unwrap(), Some(content), user)
        .await
        .unwrap()
        .id()
}

const RECIPE: &str = "# Sourdough\n\nFeed the starter.\n\n## Baking\n\nBake the sourdough loaf in a dutch oven until the crust is dark.\n\n## Storage\n\nKeep the sourdough loaf in a paper bag.\n";

#[tokio::test]
async fn documents_are_ranked_once_each_with_their_best_passage() {
    let (db, _fake, ai) = setup().await;
    let recipe = write(&db, U, "/kitchen/bread.md", RECIPE).await;
    write(
        &db,
        U,
        "/garden/tomatoes.md",
        "# Tomatoes\n\nWater them daily.\n",
    )
    .await;
    index::drain(&db, &ai, NOW).await.unwrap();

    // Several passages of one document match; it is still one hit.
    let hits = search_documents(&db, &ai, "sourdough loaf", None, U)
        .await
        .unwrap();
    assert_eq!(
        hits.len(),
        1,
        "{:?}",
        hits.iter().map(|h| &h.path).collect::<Vec<_>>()
    );
    assert_eq!(hits[0].id, recipe);
    assert_eq!(hits[0].path, "/kitchen/bread.md");
    assert!(
        hits[0].score > 0.0 && hits[0].score <= 1.0,
        "{}",
        hits[0].score
    );
    assert!(
        hits[0].snippet.contains("sourdough loaf"),
        "{:?}",
        hits[0].snippet
    );
    assert_eq!(
        hits[0].heading_path.first().map(String::as_str),
        Some("Sourdough")
    );

    // The same query over passages returns more than one of them.
    let chunks = search_chunks(&db, &ai, "sourdough loaf", None, U)
        .await
        .unwrap();
    assert!(chunks.len() > 1, "{}", chunks.len());
    assert!(chunks.iter().all(|c| c.fs_node_id == recipe));
}

#[tokio::test]
async fn a_document_is_found_by_its_path_before_it_is_indexed() {
    let (db, _fake, ai) = setup().await;
    // Never drained: no chunks exist.
    let id = write(&db, U, "/projects/zeppelin-design.md", "Lift calculations.").await;

    let hits = search_documents(&db, &ai, "zeppelin", None, U)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, id);
    // With no passage to show, the snippet is the start of the document.
    assert_eq!(hits[0].snippet, "Lift calculations.");
    assert!(hits[0].heading_path.is_empty());
}

#[tokio::test]
async fn search_sees_only_the_callers_live_documents() {
    let (db, _fake, ai) = setup().await;
    let mine = write(&db, U, "/a/quasar.md", "Notes on the quasar survey.").await;
    write(
        &db,
        OTHER,
        "/b/quasar.md",
        "Their notes on the quasar survey.",
    )
    .await;
    let gone = FsPath::new("/a/quasar-old.md").unwrap();
    write(&db, U, gone.as_str(), "Old notes on the quasar survey.").await;
    index::drain(&db, &ai, NOW).await.unwrap();
    FsNode::rm(&db, &gone, &RmOptions { recursive: false }, U)
        .await
        .unwrap();

    let docs = search_documents(&db, &ai, "quasar", None, U).await.unwrap();
    assert_eq!(docs.iter().map(|h| h.id).collect::<Vec<_>>(), vec![mine]);

    let chunks = search_chunks(&db, &ai, "quasar", None, U).await.unwrap();
    assert!(!chunks.is_empty());
    assert!(chunks.iter().all(|c| c.fs_node_id == mine));
}

#[tokio::test]
async fn the_vector_source_finds_what_the_words_do_not() {
    let (db, fake, ai) = setup().await;
    let id = write(
        &db,
        U,
        "/notes/ocean.md",
        "# Tides\n\nThe moon pulls the sea.\n",
    )
    .await;
    index::drain(&db, &ai, NOW).await.unwrap();

    // No word of the query is in the document or its path.
    let lexical = search_documents(&db, &ai, "xylophone concerto", None, U)
        .await
        .unwrap();
    assert!(lexical.is_empty());

    fake.queries_fail.store(false, Ordering::SeqCst);
    let hits = search_documents(&db, &ai, "xylophone concerto", None, U)
        .await
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, id);
    assert!(hits[0].snippet.contains("moon"), "{:?}", hits[0].snippet);
}

#[tokio::test]
async fn limit_caps_documents_not_passages() {
    let (db, _fake, ai) = setup().await;
    for n in 0..4 {
        write(
            &db,
            U,
            &format!("/pile/note-{n}.md"),
            "# Ledger\n\nThe ledger balance.\n\n## More\n\nAnother ledger entry.\n",
        )
        .await;
    }
    index::drain(&db, &ai, NOW).await.unwrap();

    let hits = search_documents(&db, &ai, "ledger", Some(3), U)
        .await
        .unwrap();
    assert_eq!(hits.len(), 3);
    let mut ids: Vec<Uuid> = hits.iter().map(|h| h.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 3, "a document appeared twice");
}

/// Refs resolve and autocomplete within the viewer's own documents only.
#[tokio::test]
async fn refs_do_not_reach_another_users_documents() {
    use pack_app::fs::refs::{DocResolver, DocSearch, RefResolver, RefSearch};

    let (db, _fake, _ai) = setup().await;
    let mine = write(&db, U, "/refs/nebula.md", "mine").await;
    let theirs = write(&db, OTHER, "/refs/nebula-private.md", "theirs").await;

    let resolved = DocResolver::new(db.clone())
        .resolve_batch(&[mine, theirs], U)
        .await;
    assert!(resolved.contains_key(&mine));
    assert!(
        !resolved.contains_key(&theirs),
        "resolved someone else's ref"
    );

    let hits = DocSearch::new(db.clone()).search("nebula", 10, U).await;
    assert_eq!(hits.len(), 1, "autocomplete leaked another user's path");
}
