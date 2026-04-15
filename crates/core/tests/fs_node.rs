mod common;

use pack_core::database::models::{
    FsError, FsNode, FsNodeType, LsOptions, ResolveState, RmOptions,
};
use pack_core::database::types::FsPath;

async fn db() -> pack_core::database::Database {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    db
}

// --- write ---

#[tokio::test]
async fn write_creates_document() {
    let db = db().await;
    let path = FsPath::new("/hello.md").unwrap();

    let node = FsNode::write(&db, &path, Some("# Hello")).await.unwrap();
    assert_eq!(node.path().as_str(), "/hello.md");
    assert_eq!(node.node_type(), FsNodeType::Document);
    assert_eq!(node.content(), Some("# Hello"));
}

#[tokio::test]
async fn write_updates_existing_document() {
    let db = db().await;
    let path = FsPath::new("/doc.md").unwrap();

    FsNode::write(&db, &path, Some("v1")).await.unwrap();
    let node = FsNode::write(&db, &path, Some("v2")).await.unwrap();
    assert_eq!(node.content(), Some("v2"));
}

#[tokio::test]
async fn write_to_root_fails() {
    let db = db().await;
    let path = FsPath::root();

    let err = FsNode::write(&db, &path, Some("nope")).await.unwrap_err();
    assert!(matches!(err, FsError::InvalidPath(_)));
}

#[tokio::test]
async fn write_with_none_content() {
    let db = db().await;
    let path = FsPath::new("/empty.md").unwrap();

    let node = FsNode::write(&db, &path, None).await.unwrap();
    assert_eq!(node.content(), None);
    assert!(node.is_document());
}

// --- cat ---

#[tokio::test]
async fn cat_returns_document() {
    let db = db().await;
    let path = FsPath::new("/readme.md").unwrap();
    FsNode::write(&db, &path, Some("content")).await.unwrap();

    let node = FsNode::cat(&db, &path).await.unwrap();
    assert_eq!(node.content(), Some("content"));
}

#[tokio::test]
async fn cat_folder_fails() {
    let db = db().await;
    let path = FsPath::new("/dir").unwrap();
    FsNode::mkdir(&db, &path).await.unwrap();

    let err = FsNode::cat(&db, &path).await.unwrap_err();
    assert!(matches!(err, FsError::NotADocument(_)));
}

#[tokio::test]
async fn cat_missing_fails() {
    let db = db().await;
    let path = FsPath::new("/ghost.md").unwrap();

    let err = FsNode::cat(&db, &path).await.unwrap_err();
    assert!(matches!(err, FsError::NotFound(_)));
}

// --- cat_by_id ---

#[tokio::test]
async fn cat_by_id_works() {
    let db = db().await;
    let path = FsPath::new("/byid.md").unwrap();
    let written = FsNode::write(&db, &path, Some("found me")).await.unwrap();

    let node = FsNode::cat_by_id(&db, written.id()).await.unwrap();
    assert_eq!(node.content(), Some("found me"));
}

// --- mkdir ---

#[tokio::test]
async fn mkdir_creates_folder() {
    let db = db().await;
    let path = FsPath::new("/projects").unwrap();

    let node = FsNode::mkdir(&db, &path).await.unwrap();
    assert_eq!(node.node_type(), FsNodeType::Folder);
    assert_eq!(node.path().as_str(), "/projects");
}

#[tokio::test]
async fn mkdir_is_idempotent() {
    let db = db().await;
    let path = FsPath::new("/stuff").unwrap();

    let a = FsNode::mkdir(&db, &path).await.unwrap();
    let b = FsNode::mkdir(&db, &path).await.unwrap();
    assert_eq!(a.id(), b.id());
}

#[tokio::test]
async fn mkdir_root_fails() {
    let db = db().await;
    let path = FsPath::root();

    let err = FsNode::mkdir(&db, &path).await.unwrap_err();
    assert!(matches!(err, FsError::InvalidPath(_)));
}

// --- ls ---

#[tokio::test]
async fn ls_root_shows_children() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("a"))
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("b"))
        .await
        .unwrap();

    let nodes = FsNode::ls(&db, &FsPath::root(), &Default::default())
        .await
        .unwrap();
    assert_eq!(nodes.len(), 2);
}

#[tokio::test]
async fn ls_derives_virtual_folders() {
    let db = db().await;
    // Write a deeply nested doc — /projects/ should appear as a virtual folder
    FsNode::write(
        &db,
        &FsPath::new("/projects/alpha/readme.md").unwrap(),
        Some("deep"),
    )
    .await
    .unwrap();

    let nodes = FsNode::ls(&db, &FsPath::root(), &Default::default())
        .await
        .unwrap();
    assert_eq!(nodes.len(), 1);
    let folder = &nodes[0];
    assert_eq!(folder.path().as_str(), "/projects");
    assert!(folder.is_folder());
    assert!(folder.is_virtual());
}

#[tokio::test]
async fn ls_deep_returns_all_descendants() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a/b/c.md").unwrap(), Some("c"))
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/a/d.md").unwrap(), Some("d"))
        .await
        .unwrap();

    let nodes = FsNode::ls(&db, &FsPath::new("/a").unwrap(), &LsOptions { deep: true })
        .await
        .unwrap();
    assert_eq!(nodes.len(), 2);
}

#[tokio::test]
async fn ls_document_fails() {
    let db = db().await;
    let path = FsPath::new("/file.md").unwrap();
    FsNode::write(&db, &path, Some("x")).await.unwrap();

    let err = FsNode::ls(&db, &path, &Default::default())
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotAFolder(_)));
}

// --- resolve ---

#[tokio::test]
async fn resolve_states() {
    let db = db().await;

    // Nothing
    let r = FsNode::resolve(&db, &FsPath::new("/nope").unwrap())
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Nothing);

    // Document
    let path = FsPath::new("/doc.md").unwrap();
    FsNode::write(&db, &path, Some("x")).await.unwrap();
    let r = FsNode::resolve(&db, &path).await.unwrap();
    assert_eq!(r.state, ResolveState::Document);

    // Folder (sentinel)
    let dir = FsPath::new("/dir").unwrap();
    FsNode::mkdir(&db, &dir).await.unwrap();
    let r = FsNode::resolve(&db, &dir).await.unwrap();
    assert_eq!(r.state, ResolveState::Folder);

    // Virtual — created by having a descendant
    FsNode::write(&db, &FsPath::new("/virt/child.md").unwrap(), Some("y"))
        .await
        .unwrap();
    let r = FsNode::resolve(&db, &FsPath::new("/virt").unwrap())
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Virtual);
}

// --- rm ---

#[tokio::test]
async fn rm_document() {
    let db = db().await;
    let path = FsPath::new("/gone.md").unwrap();
    FsNode::write(&db, &path, Some("bye")).await.unwrap();

    FsNode::rm(&db, &path, &Default::default()).await.unwrap();
    let r = FsNode::resolve(&db, &path).await.unwrap();
    assert_eq!(r.state, ResolveState::Nothing);
}

#[tokio::test]
async fn rm_nonempty_folder_fails_without_recursive() {
    let db = db().await;
    let dir = FsPath::new("/stuff").unwrap();
    FsNode::mkdir(&db, &dir).await.unwrap();
    FsNode::write(&db, &FsPath::new("/stuff/a.md").unwrap(), Some("a"))
        .await
        .unwrap();

    let err = FsNode::rm(&db, &dir, &Default::default())
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotEmpty(_)));
}

#[tokio::test]
async fn rm_recursive() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/tree").unwrap())
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/tree/leaf.md").unwrap(), Some("x"))
        .await
        .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/tree").unwrap(),
        &RmOptions { recursive: true },
    )
    .await
    .unwrap();

    let nodes = FsNode::dump(&db).await.unwrap();
    assert!(nodes.is_empty());
}

#[tokio::test]
async fn rm_missing_fails() {
    let db = db().await;
    let err = FsNode::rm(&db, &FsPath::new("/nope").unwrap(), &Default::default())
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotFound(_)));
}

#[tokio::test]
async fn rm_document_archives_chunks() {
    let db = db().await;
    let path = FsPath::new("/has-chunks.md").unwrap();
    let node = FsNode::write(&db, &path, Some("body")).await.unwrap();
    let fs_node_id = node.id();

    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, content_hash) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector, \
                 digest(E'\\x1F' || 'c', 'sha256'))",
    )
    .bind(fs_node_id)
    .execute(&*db)
    .await
    .unwrap();

    FsNode::rm(&db, &path, &Default::default()).await.unwrap();

    let row: (
        Option<uuid::Uuid>,
        uuid::Uuid,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT fs_node_id, source_fs_node_id, archived_at \
             FROM document_chunk WHERE source_fs_node_id = $1",
    )
    .bind(fs_node_id)
    .fetch_one(&*db)
    .await
    .unwrap();
    assert_eq!(row.0, None, "fs_node_id should be cleared by SET NULL");
    assert_eq!(
        row.1, fs_node_id,
        "source_fs_node_id should preserve lineage"
    );
    assert!(row.2.is_some(), "archived_at should be set");
}

#[tokio::test]
async fn rm_recursive_archives_descendant_chunks() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/folder").unwrap())
        .await
        .unwrap();
    let leaf_path = FsPath::new("/folder/doc.md").unwrap();
    let leaf = FsNode::write(&db, &leaf_path, Some("x")).await.unwrap();
    let leaf_id = leaf.id();

    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding, content_hash) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector, \
                 digest(E'\\x1F' || 'c', 'sha256'))",
    )
    .bind(leaf_id)
    .execute(&*db)
    .await
    .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/folder").unwrap(),
        &RmOptions { recursive: true },
    )
    .await
    .unwrap();

    let archived_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT archived_at FROM document_chunk WHERE source_fs_node_id = $1")
            .bind(leaf_id)
            .fetch_one(&*db)
            .await
            .unwrap();
    assert!(
        archived_at.is_some(),
        "descendant chunks should be archived"
    );
}

// --- mv ---

#[tokio::test]
async fn mv_document() {
    let db = db().await;
    let src = FsPath::new("/old.md").unwrap();
    let dst = FsPath::new("/new.md").unwrap();
    FsNode::write(&db, &src, Some("moving")).await.unwrap();

    let node = FsNode::mv(&db, &src, &dst).await.unwrap();
    assert_eq!(node.path().as_str(), "/new.md");
    assert_eq!(node.content(), Some("moving"));

    // Source is gone
    let r = FsNode::resolve(&db, &src).await.unwrap();
    assert_eq!(r.state, ResolveState::Nothing);
}

#[tokio::test]
async fn mv_folder_moves_descendants() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/src").unwrap())
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/src/file.md").unwrap(), Some("x"))
        .await
        .unwrap();

    FsNode::mv(
        &db,
        &FsPath::new("/src").unwrap(),
        &FsPath::new("/dst").unwrap(),
    )
    .await
    .unwrap();

    // Child moved too
    let child = FsNode::cat(&db, &FsPath::new("/dst/file.md").unwrap())
        .await
        .unwrap();
    assert_eq!(child.content(), Some("x"));
}

#[tokio::test]
async fn mv_to_existing_fails() {
    let db = db().await;
    let a = FsPath::new("/a.md").unwrap();
    let b = FsPath::new("/b.md").unwrap();
    FsNode::write(&db, &a, Some("a")).await.unwrap();
    FsNode::write(&db, &b, Some("b")).await.unwrap();

    let err = FsNode::mv(&db, &a, &b).await.unwrap_err();
    assert!(matches!(err, FsError::AlreadyExists(_)));
}

// --- stat ---

#[tokio::test]
async fn stat_document() {
    let db = db().await;
    let path = FsPath::new("/stat.md").unwrap();
    FsNode::write(&db, &path, Some("hello")).await.unwrap();

    let stat = FsNode::stat(&db, &path).await.unwrap();
    assert_eq!(stat.node_type, FsNodeType::Document);
    assert_eq!(stat.size, Some(5));
}

#[tokio::test]
async fn stat_virtual_folder() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/vdir/child.md").unwrap(), Some("x"))
        .await
        .unwrap();

    let stat = FsNode::stat(&db, &FsPath::new("/vdir").unwrap())
        .await
        .unwrap();
    assert_eq!(stat.node_type, FsNodeType::Folder);
    assert_eq!(stat.size, None);
}

// --- trigger enforcement ---

#[tokio::test]
async fn trigger_prevents_doc_under_doc() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/file.md").unwrap(), Some("x"))
        .await
        .unwrap();

    // Attempting to write under a document path should fail
    let err = FsNode::write(&db, &FsPath::new("/file.md/nested.md").unwrap(), Some("y")).await;
    assert!(err.is_err());
}

#[tokio::test]
async fn trigger_prevents_doc_where_children_exist() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/parent/child.md").unwrap(), Some("x"))
        .await
        .unwrap();

    // Can't create a document at /parent because children exist (virtual folder)
    let err = FsNode::write(&db, &FsPath::new("/parent").unwrap(), Some("y")).await;
    assert!(err.is_err());
}

// --- dump ---

#[tokio::test]
async fn dump_returns_all() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("a"))
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("b"))
        .await
        .unwrap();
    FsNode::mkdir(&db, &FsPath::new("/dir").unwrap())
        .await
        .unwrap();

    let all = FsNode::dump(&db).await.unwrap();
    assert_eq!(all.len(), 3);
}
