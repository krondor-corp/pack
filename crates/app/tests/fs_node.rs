mod common;

use common::TEST_USER_ID as U;

use pack_app::fs::FsPath;
use pack_app::fs::{Document, FsError, FsNode, FsNodeType, LsOptions, ResolveState, RmOptions};

async fn db() -> pack_app::db::Database {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    db
}

// --- write ---

#[tokio::test]
async fn write_creates_document() {
    let db = db().await;
    let path = FsPath::new("/hello.md").unwrap();

    let node = FsNode::write(&db, &path, Some("# Hello"), U).await.unwrap();
    assert_eq!(node.path().as_str(), "/hello.md");
    assert_eq!(node.node_type(), FsNodeType::Document);
    assert_eq!(node.content(), Some("# Hello"));
    assert_eq!(node.user_id(), U);
}

#[tokio::test]
async fn write_updates_existing_document() {
    let db = db().await;
    let path = FsPath::new("/doc.md").unwrap();

    FsNode::write(&db, &path, Some("v1"), U).await.unwrap();
    let node = FsNode::write(&db, &path, Some("v2"), U).await.unwrap();
    assert_eq!(node.content(), Some("v2"));
}

#[tokio::test]
async fn write_to_root_fails() {
    let db = db().await;
    let path = FsPath::root();

    let err = FsNode::write(&db, &path, Some("nope"), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::InvalidPath(_)));
}

#[tokio::test]
async fn write_with_none_content() {
    let db = db().await;
    let path = FsPath::new("/empty.md").unwrap();

    let node = FsNode::write(&db, &path, None, U).await.unwrap();
    assert_eq!(node.content(), None);
    assert!(node.is_document());
}

// --- cat ---

#[tokio::test]
async fn cat_returns_document() {
    let db = db().await;
    let path = FsPath::new("/readme.md").unwrap();
    FsNode::write(&db, &path, Some("content"), U).await.unwrap();

    let node = Document::read(&db, &path, U).await.unwrap();
    assert_eq!(node.content(), "content");
}

#[tokio::test]
async fn cat_folder_fails() {
    let db = db().await;
    let path = FsPath::new("/dir").unwrap();
    FsNode::mkdir(&db, &path, U).await.unwrap();

    let err = Document::read(&db, &path, U).await.unwrap_err();
    assert!(matches!(err, FsError::NotADocument(_)));
}

#[tokio::test]
async fn cat_missing_fails() {
    let db = db().await;
    let path = FsPath::new("/ghost.md").unwrap();

    let err = Document::read(&db, &path, U).await.unwrap_err();
    assert!(matches!(err, FsError::NotFound(_)));
}

// --- cat_by_id ---

#[tokio::test]
async fn cat_by_id_works() {
    let db = db().await;
    let path = FsPath::new("/byid.md").unwrap();
    let written = FsNode::write(&db, &path, Some("found me"), U)
        .await
        .unwrap();

    let node = Document::by_id(&db, written.id()).await.unwrap();
    assert_eq!(node.content(), "found me");
}

// --- mkdir ---

#[tokio::test]
async fn mkdir_creates_folder() {
    let db = db().await;
    let path = FsPath::new("/projects").unwrap();

    let node = FsNode::mkdir(&db, &path, U).await.unwrap();
    assert_eq!(node.node_type(), FsNodeType::Folder);
    assert_eq!(node.path().as_str(), "/projects");
}

#[tokio::test]
async fn mkdir_is_idempotent() {
    let db = db().await;
    let path = FsPath::new("/stuff").unwrap();

    let a = FsNode::mkdir(&db, &path, U).await.unwrap();
    let b = FsNode::mkdir(&db, &path, U).await.unwrap();
    assert_eq!(a.id(), b.id());
}

#[tokio::test]
async fn mkdir_root_fails() {
    let db = db().await;
    let path = FsPath::root();

    let err = FsNode::mkdir(&db, &path, U).await.unwrap_err();
    assert!(matches!(err, FsError::InvalidPath(_)));
}

// --- ls ---

#[tokio::test]
async fn ls_root_shows_children() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("a"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("b"), U)
        .await
        .unwrap();

    let nodes = FsNode::ls(&db, &FsPath::root(), &Default::default(), U)
        .await
        .unwrap();
    assert_eq!(nodes.len(), 2);
}

#[tokio::test]
async fn ls_derives_virtual_folders() {
    let db = db().await;
    FsNode::write(
        &db,
        &FsPath::new("/projects/alpha/readme.md").unwrap(),
        Some("deep"),
        U,
    )
    .await
    .unwrap();

    let nodes = FsNode::ls(&db, &FsPath::root(), &Default::default(), U)
        .await
        .unwrap();
    assert_eq!(nodes.len(), 1);
    let folder = &nodes[0];
    assert_eq!(folder.path().as_str(), "/projects");
    assert!(folder.is_folder());
    // Writing a nested document creates its folders as real rows.
    assert!(!folder.id().is_nil());
}

#[tokio::test]
async fn ls_deep_returns_all_descendants() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a/b/c.md").unwrap(), Some("c"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/a/d.md").unwrap(), Some("d"), U)
        .await
        .unwrap();

    let nodes = FsNode::ls(
        &db,
        &FsPath::new("/a").unwrap(),
        &LsOptions {
            deep: true,
            ..Default::default()
        },
        U,
    )
    .await
    .unwrap();
    // Folders are rows now, so /a/b is listed alongside the two documents.
    let paths: Vec<&str> = nodes.iter().map(|n| n.path().as_str()).collect();
    assert_eq!(paths, ["/a/b", "/a/b/c.md", "/a/d.md"]);
}

#[tokio::test]
async fn ls_document_fails() {
    let db = db().await;
    let path = FsPath::new("/file.md").unwrap();
    FsNode::write(&db, &path, Some("x"), U).await.unwrap();

    let err = FsNode::ls(&db, &path, &Default::default(), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotAFolder(_)));
}

// --- resolve ---

#[tokio::test]
async fn resolve_states() {
    let db = db().await;

    let r = FsNode::resolve(&db, &FsPath::new("/nope").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Nothing);

    let path = FsPath::new("/doc.md").unwrap();
    FsNode::write(&db, &path, Some("x"), U).await.unwrap();
    let r = FsNode::resolve(&db, &path, U).await.unwrap();
    assert_eq!(r.state, ResolveState::Document);

    let dir = FsPath::new("/dir").unwrap();
    FsNode::mkdir(&db, &dir, U).await.unwrap();
    let r = FsNode::resolve(&db, &dir, U).await.unwrap();
    assert_eq!(r.state, ResolveState::Folder);

    FsNode::write(&db, &FsPath::new("/virt/child.md").unwrap(), Some("y"), U)
        .await
        .unwrap();
    let r = FsNode::resolve(&db, &FsPath::new("/virt").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Folder);
    assert!(r.node.is_some(), "an implied folder is a real row");
}

// --- rm ---

#[tokio::test]
async fn rm_document() {
    let db = db().await;
    let path = FsPath::new("/gone.md").unwrap();
    FsNode::write(&db, &path, Some("bye"), U).await.unwrap();

    FsNode::rm(&db, &path, &Default::default(), U)
        .await
        .unwrap();
    let r = FsNode::resolve(&db, &path, U).await.unwrap();
    assert_eq!(r.state, ResolveState::Nothing);
}

#[tokio::test]
async fn rm_nonempty_folder_fails_without_recursive() {
    let db = db().await;
    let dir = FsPath::new("/stuff").unwrap();
    FsNode::mkdir(&db, &dir, U).await.unwrap();
    FsNode::write(&db, &FsPath::new("/stuff/a.md").unwrap(), Some("a"), U)
        .await
        .unwrap();

    let err = FsNode::rm(&db, &dir, &Default::default(), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotEmpty(_)));
}

#[tokio::test]
async fn rm_recursive() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/tree").unwrap(), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/tree/leaf.md").unwrap(), Some("x"), U)
        .await
        .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/tree").unwrap(),
        &RmOptions { recursive: true },
        U,
    )
    .await
    .unwrap();

    let all = FsNode::dump(&db).await.unwrap();
    assert!(all.is_empty());
}

#[tokio::test]
async fn rm_missing_fails() {
    let db = db().await;
    let err = FsNode::rm(&db, &FsPath::new("/nope").unwrap(), &Default::default(), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotFound(_)));
}

#[tokio::test]
async fn rm_document_archives_chunks() {
    let db = db().await;
    let path = FsPath::new("/has-chunks.md").unwrap();
    let node = FsNode::write(&db, &path, Some("body"), U).await.unwrap();
    let fs_node_id = node.id();

    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector)",
    )
    .bind(fs_node_id)
    .execute(&*db)
    .await
    .unwrap();

    FsNode::rm(&db, &path, &Default::default(), U)
        .await
        .unwrap();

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
    assert_eq!(
        row.0,
        Some(fs_node_id),
        "the chunk stays attached to its archived node"
    );
    assert_eq!(
        row.1, fs_node_id,
        "source_fs_node_id should preserve lineage"
    );
    assert!(row.2.is_some(), "archived_at should be set");
}

#[tokio::test]
async fn rm_recursive_archives_descendant_chunks() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/folder").unwrap(), U)
        .await
        .unwrap();
    let leaf_path = FsPath::new("/folder/doc.md").unwrap();
    let leaf = FsNode::write(&db, &leaf_path, Some("x"), U).await.unwrap();
    let leaf_id = leaf.id();

    sqlx::query(
        "INSERT INTO document_chunk \
         (fs_node_id, source_fs_node_id, position, heading_path, content, embedding) \
         VALUES ($1, $1, 0, ARRAY[]::text[], 'c', array_fill(0::real, ARRAY[1024])::vector)",
    )
    .bind(leaf_id)
    .execute(&*db)
    .await
    .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/folder").unwrap(),
        &RmOptions { recursive: true },
        U,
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
    FsNode::write(&db, &src, Some("moving"), U).await.unwrap();

    let node = FsNode::mv(&db, &src, &dst, U).await.unwrap();
    assert_eq!(node.path().as_str(), "/new.md");
    assert_eq!(node.content(), Some("moving"));

    let r = FsNode::resolve(&db, &src, U).await.unwrap();
    assert_eq!(r.state, ResolveState::Nothing);
}

#[tokio::test]
async fn mv_folder_moves_descendants() {
    let db = db().await;
    FsNode::mkdir(&db, &FsPath::new("/src").unwrap(), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/src/file.md").unwrap(), Some("x"), U)
        .await
        .unwrap();

    FsNode::mv(
        &db,
        &FsPath::new("/src").unwrap(),
        &FsPath::new("/dst").unwrap(),
        U,
    )
    .await
    .unwrap();

    let child = Document::read(&db, &FsPath::new("/dst/file.md").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(child.content(), "x");
}

#[tokio::test]
async fn mv_to_existing_fails() {
    let db = db().await;
    let a = FsPath::new("/a.md").unwrap();
    let b = FsPath::new("/b.md").unwrap();
    FsNode::write(&db, &a, Some("a"), U).await.unwrap();
    FsNode::write(&db, &b, Some("b"), U).await.unwrap();

    let err = FsNode::mv(&db, &a, &b, U).await.unwrap_err();
    assert!(matches!(err, FsError::AlreadyExists(_)));
}

// --- stat ---

#[tokio::test]
async fn stat_document() {
    let db = db().await;
    let path = FsPath::new("/stat.md").unwrap();
    FsNode::write(&db, &path, Some("hello"), U).await.unwrap();

    let stat = FsNode::stat(&db, &path, U).await.unwrap();
    assert_eq!(stat.node_type, FsNodeType::Document);
    assert_eq!(stat.size, Some(5));
}

#[tokio::test]
async fn stat_virtual_folder() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/vdir/child.md").unwrap(), Some("x"), U)
        .await
        .unwrap();

    let stat = FsNode::stat(&db, &FsPath::new("/vdir").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(stat.node_type, FsNodeType::Folder);
    assert_eq!(stat.size, None);
}

// --- trigger enforcement ---

#[tokio::test]
async fn trigger_prevents_doc_under_doc() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/file.md").unwrap(), Some("x"), U)
        .await
        .unwrap();

    let err = FsNode::write(
        &db,
        &FsPath::new("/file.md/nested.md").unwrap(),
        Some("y"),
        U,
    )
    .await;
    assert!(err.is_err());
}

#[tokio::test]
async fn trigger_prevents_doc_where_children_exist() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/parent/child.md").unwrap(), Some("x"), U)
        .await
        .unwrap();

    let err = FsNode::write(&db, &FsPath::new("/parent").unwrap(), Some("y"), U).await;
    assert!(err.is_err());
}

// --- dump ---

#[tokio::test]
async fn dump_returns_all() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("a"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/b.md").unwrap(), Some("b"), U)
        .await
        .unwrap();
    FsNode::mkdir(&db, &FsPath::new("/dir").unwrap(), U)
        .await
        .unwrap();

    let all = FsNode::dump(&db).await.unwrap();
    assert_eq!(all.len(), 3);
}

// --- cross-user isolation ---

#[tokio::test]
async fn cross_user_paths_are_isolated() {
    let db = db().await;
    let other = uuid::uuid!("22222222-2222-2222-2222-222222222222");
    common::insert_user(&db, other, "other@example.com").await;

    // Both users write /shared.md — must not collide.
    FsNode::write(&db, &FsPath::new("/shared.md").unwrap(), Some("mine"), U)
        .await
        .unwrap();
    FsNode::write(
        &db,
        &FsPath::new("/shared.md").unwrap(),
        Some("yours"),
        other,
    )
    .await
    .unwrap();

    assert_eq!(
        Document::read(&db, &FsPath::new("/shared.md").unwrap(), U)
            .await
            .unwrap()
            .content(),
        "mine"
    );
    assert_eq!(
        Document::read(&db, &FsPath::new("/shared.md").unwrap(), other)
            .await
            .unwrap()
            .content(),
        "yours"
    );

    // User U's ls only shows their own row.
    let u_list = FsNode::ls(&db, &FsPath::root(), &Default::default(), U)
        .await
        .unwrap();
    assert_eq!(u_list.len(), 1);
    assert_eq!(u_list[0].user_id(), U);
}

// --- locking ---

#[tokio::test]
async fn locked_document_refuses_writes_edits_and_rm() {
    let db = db().await;
    let path = FsPath::new("/frozen.md").unwrap();
    FsNode::write(&db, &path, Some("final"), U).await.unwrap();

    let doc = Document::read(&db, &path, U).await.unwrap();
    let doc = doc.lock(&db).await.unwrap();
    assert!(doc.is_locked());

    // Content writes refuse (path + id forms).
    let err = FsNode::write(&db, &path, Some("sneaky"), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::Locked(_)), "write: {err:?}");
    let err = FsNode::write_by_id(&db, doc.id(), Some("sneaky"))
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::Locked(_)), "write_by_id: {err:?}");

    // Deletion refuses — directly and via recursive parent rm.
    let err = FsNode::rm(&db, &path, &RmOptions { recursive: false }, U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::Locked(_)), "rm: {err:?}");

    let nested = FsPath::new("/vault/frozen.md").unwrap();
    FsNode::write(&db, &nested, Some("final"), U).await.unwrap();
    Document::read(&db, &nested, U)
        .await
        .unwrap()
        .lock(&db)
        .await
        .unwrap();
    let err = FsNode::rm(
        &db,
        &FsPath::new("/vault").unwrap(),
        &RmOptions { recursive: true },
        U,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, FsError::Locked(_)), "recursive rm: {err:?}");

    // Content untouched throughout.
    let doc = Document::read(&db, &path, U).await.unwrap();
    assert_eq!(doc.content(), "final");

    // Unlock restores normal behavior.
    let doc = doc.unlock(&db).await.unwrap();
    assert!(!doc.is_locked());
    FsNode::write(&db, &path, Some("v2"), U).await.unwrap();
    FsNode::rm(&db, &path, &RmOptions { recursive: false }, U)
        .await
        .unwrap();
}

#[tokio::test]
async fn lock_is_idempotent_and_keeps_first_timestamp() {
    let db = db().await;
    let path = FsPath::new("/once.md").unwrap();
    FsNode::write(&db, &path, Some("x"), U).await.unwrap();

    let doc = Document::read(&db, &path, U).await.unwrap();
    let first = doc.lock(&db).await.unwrap();
    let t1 = *first.locked_at().unwrap();
    let second = first.lock(&db).await.unwrap();
    assert_eq!(*second.locked_at().unwrap(), t1);
}

// --- tree storage ---

async fn path_of(db: &pack_app::db::Database, id: uuid::Uuid) -> String {
    sqlx::query_scalar("SELECT path FROM fs_node WHERE id = $1")
        .bind(id)
        .fetch_one(&**db)
        .await
        .unwrap()
}

#[tokio::test]
async fn rm_archives_the_row_and_frees_the_path() {
    let db = db().await;
    let path = FsPath::new("/note.md").unwrap();
    let first = FsNode::write(&db, &path, Some("one"), U).await.unwrap();
    FsNode::rm(&db, &path, &Default::default(), U)
        .await
        .unwrap();

    let archived: bool =
        sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM fs_node WHERE id = $1")
            .bind(first.id())
            .fetch_one(&*db)
            .await
            .unwrap();
    assert!(archived, "the row is kept, archived");
    let r = FsNode::resolve(&db, &path, U).await.unwrap();
    assert_eq!(r.state, ResolveState::Nothing);

    let second = FsNode::write(&db, &path, Some("two"), U).await.unwrap();
    assert_ne!(second.id(), first.id(), "the path is reused by a new node");
    assert!(
        FsNode::write_by_id(&db, first.id(), Some("late"))
            .await
            .is_err(),
        "a removed document refuses writes by id"
    );
}

#[tokio::test]
async fn rm_recursive_archives_the_whole_subtree() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/a/b/c.md").unwrap(), Some("c"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/a/d.md").unwrap(), Some("d"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/keep.md").unwrap(), Some("k"), U)
        .await
        .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/a").unwrap(),
        &RmOptions { recursive: true },
        U,
    )
    .await
    .unwrap();

    let live = FsNode::dump(&db).await.unwrap();
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].path().as_str(), "/keep.md");
    let kept: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM fs_node WHERE archived_at IS NOT NULL")
            .fetch_one(&*db)
            .await
            .unwrap();
    assert_eq!(
        kept, 4,
        "/a, /a/b, /a/b/c.md and /a/d.md are archived, not deleted"
    );
}

#[tokio::test]
async fn rm_of_a_folder_does_not_touch_a_lookalike_sibling() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/my_notes/a.md").unwrap(), Some("a"), U)
        .await
        .unwrap();
    FsNode::write(&db, &FsPath::new("/my-notes/b.md").unwrap(), Some("b"), U)
        .await
        .unwrap();

    FsNode::rm(
        &db,
        &FsPath::new("/my_notes").unwrap(),
        &RmOptions { recursive: true },
        U,
    )
    .await
    .unwrap();

    let r = FsNode::resolve(&db, &FsPath::new("/my-notes/b.md").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Document);
}

#[tokio::test]
async fn mv_folder_keeps_ids_and_rederives_every_descendant_path() {
    let db = db().await;
    let deep = FsNode::write(&db, &FsPath::new("/src/x/y/deep.md").unwrap(), Some("d"), U)
        .await
        .unwrap();
    let shallow = FsNode::write(&db, &FsPath::new("/src/top.md").unwrap(), Some("t"), U)
        .await
        .unwrap();

    let moved = FsNode::mv(
        &db,
        &FsPath::new("/src").unwrap(),
        &FsPath::new("/archive/2026/dst").unwrap(),
        U,
    )
    .await
    .unwrap();

    assert_eq!(moved.path().as_str(), "/archive/2026/dst");
    assert_eq!(
        path_of(&db, deep.id()).await,
        "/archive/2026/dst/x/y/deep.md"
    );
    assert_eq!(path_of(&db, shallow.id()).await, "/archive/2026/dst/top.md");
    let r = FsNode::resolve(&db, &FsPath::new("/src").unwrap(), U)
        .await
        .unwrap();
    assert_eq!(r.state, ResolveState::Nothing);
}

#[tokio::test]
async fn mv_handles_multibyte_names() {
    let db = db().await;
    let doc = FsNode::write(
        &db,
        &FsPath::new("/café/naïve/日本.md").unwrap(),
        Some("d"),
        U,
    )
    .await
    .unwrap();

    FsNode::mv(
        &db,
        &FsPath::new("/café").unwrap(),
        &FsPath::new("/thé").unwrap(),
        U,
    )
    .await
    .unwrap();

    assert_eq!(path_of(&db, doc.id()).await, "/thé/naïve/日本.md");
}

#[tokio::test]
async fn nothing_can_be_created_under_a_document() {
    let db = db().await;
    FsNode::write(&db, &FsPath::new("/doc.md").unwrap(), Some("d"), U)
        .await
        .unwrap();

    let err = FsNode::write(&db, &FsPath::new("/doc.md/child.md").unwrap(), Some("c"), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotAFolder(_)), "{err:?}");
    let err = FsNode::mkdir(&db, &FsPath::new("/doc.md/sub").unwrap(), U)
        .await
        .unwrap_err();
    assert!(matches!(err, FsError::NotAFolder(_)), "{err:?}");
}

#[tokio::test]
async fn the_database_refuses_a_move_into_its_own_subtree() {
    let db = db().await;
    let child = FsNode::mkdir(&db, &FsPath::new("/a/b").unwrap(), U)
        .await
        .unwrap();
    let parent_id = child.parent_id().unwrap();

    // Bypass the application check: the trigger is the last line of defence.
    let err = sqlx::query("UPDATE fs_node SET parent_id = $1 WHERE id = $2")
        .bind(child.id())
        .bind(parent_id)
        .execute(&*db)
        .await
        .unwrap_err();
    let code = err.as_database_error().and_then(|d| d.code()).unwrap();
    assert_eq!(code, "PF005");
}

#[tokio::test]
async fn path_cannot_be_written_directly() {
    let db = db().await;
    let node = FsNode::write(&db, &FsPath::new("/real.md").unwrap(), Some("r"), U)
        .await
        .unwrap();
    sqlx::query("UPDATE fs_node SET path = '/forged.md' WHERE id = $1")
        .bind(node.id())
        .execute(&*db)
        .await
        .unwrap();
    assert_eq!(path_of(&db, node.id()).await, "/real.md");
}

#[tokio::test]
async fn concurrent_writes_to_a_new_path_make_one_node() {
    let db = db().await;
    let path = FsPath::new("/race/new.md").unwrap();
    let (a, b) = tokio::join!(
        FsNode::write(&db, &path, Some("a"), U),
        FsNode::write(&db, &path, Some("b"), U),
    );
    assert_eq!(a.unwrap().id(), b.unwrap().id());
    assert_eq!(
        FsNode::dump(&db).await.unwrap().len(),
        2,
        "/race and /race/new.md"
    );
}
