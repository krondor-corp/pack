//! Live-editing rooms (`fs/sync`): what survives eviction, a failed save,
//! and a change made from outside the editor.

mod common;

use std::time::Duration;

use pack_app::db::Database;
use pack_app::events::{AppEvent, DocSyncEvent, EventBus};
use pack_app::fs::sync::{DocSyncManager, SyncError};
use pack_app::fs::{FsNode, FsPath};
use pack_wasm::crdt;
use uuid::Uuid;

const U: Uuid = common::TEST_USER_ID;

async fn setup() -> (Database, DocSyncManager, EventBus) {
    let db = common::setup_db().await;
    common::clear_fs_nodes(&db).await;
    let events = EventBus::new(64);
    let sync = DocSyncManager::new(db.clone(), events.clone());
    (db, sync, events)
}

async fn create(db: &Database, path: &str, content: &str) -> Uuid {
    FsNode::write(db, &FsPath::new(path).unwrap(), Some(content), U)
        .await
        .unwrap()
        .id()
}

async fn stored(db: &Database, id: Uuid) -> String {
    let content: Option<String> = sqlx::query_scalar("SELECT content FROM fs_node WHERE id = $1")
        .bind(id)
        .fetch_one(&**db)
        .await
        .unwrap();
    content.unwrap_or_default()
}

/// An editor tab: its own copy of the document, built from the server state.
struct Editor(crdt::Doc);

impl Editor {
    async fn open(sync: &DocSyncManager, id: Uuid) -> Self {
        let state = sync.get_state(id, U).await.unwrap();
        Self(crdt::from_state(&state).unwrap())
    }

    /// Type at the end of the document; returns the update to send.
    fn type_text(&self, text: &str) -> Vec<u8> {
        let next = format!("{}{text}", self.text());
        crdt::set_text(&self.0, &next)
    }

    fn text(&self) -> String {
        crdt::get_text(&self.0)
    }
}

#[tokio::test]
async fn an_editor_open_across_an_eviction_keeps_editing() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "hello").await;

    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" world"))
        .await
        .unwrap();
    sync.flush_all().await;
    assert_eq!(stored(&db, id).await, "hello world");

    // The tab sits idle, the room is dropped, then the user types again.
    sync.evict_idle(Duration::ZERO);
    sync.apply_update(id, U, &editor.type_text("!"))
        .await
        .unwrap();
    sync.flush_all().await;

    assert_eq!(stored(&db, id).await, "hello world!");
    assert_eq!(editor.text(), "hello world!");
}

#[tokio::test]
async fn an_editor_that_never_typed_survives_an_eviction_too() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "hello").await;

    // Opened and left alone: nothing was ever saved from this room.
    let editor = Editor::open(&sync, id).await;
    sync.evict_idle(Duration::ZERO);

    sync.apply_update(id, U, &editor.type_text(" there"))
        .await
        .unwrap();
    sync.flush_all().await;
    assert_eq!(stored(&db, id).await, "hello there");
}

#[tokio::test]
async fn a_room_with_unsaved_text_is_never_evicted() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "hello").await;
    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" unsaved"))
        .await
        .unwrap();

    sync.evict_idle(Duration::ZERO);
    sync.flush_all().await;

    assert_eq!(stored(&db, id).await, "hello unsaved");
}

#[tokio::test]
async fn a_failed_save_is_retried() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "hello").await;
    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" kept"))
        .await
        .unwrap();

    // The save is refused: the document was locked behind the room's back.
    sqlx::query("UPDATE fs_node SET locked_at = NOW() WHERE id = $1")
        .bind(id)
        .execute(&*db)
        .await
        .unwrap();
    assert_eq!(sync.flush_all().await, 0);
    assert!(matches!(sync.flush(id).await, Err(SyncError::Locked(_))));
    assert_eq!(stored(&db, id).await, "hello");

    // Still held, even past eviction, and saved once the cause is gone.
    sync.evict_idle(Duration::ZERO);
    sqlx::query("UPDATE fs_node SET locked_at = NULL WHERE id = $1")
        .bind(id)
        .execute(&*db)
        .await
        .unwrap();
    assert_eq!(sync.flush_all().await, 1);
    assert_eq!(stored(&db, id).await, "hello kept");
}

#[tokio::test]
async fn a_change_from_outside_reaches_the_database_and_the_open_editor() {
    let (db, sync, events) = setup().await;
    let id = create(&db, "/a.md", "draft").await;
    let editor = Editor::open(&sync, id).await;
    let mut inbox = events.subscribe();

    sync.set_text(id, U, None, "rewritten by an agent")
        .await
        .unwrap();
    assert_eq!(
        stored(&db, id).await,
        "rewritten by an agent",
        "saved at once"
    );

    // The editor receives it as an ordinary update and converges.
    let envelope = inbox.recv().await.unwrap();
    let AppEvent::DocSync(DocSyncEvent::Update { node_id, data }) = envelope.event else {
        panic!("expected a doc sync update");
    };
    assert_eq!(node_id, id);
    let update = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data).unwrap();
    crdt::apply_update(&editor.0, &update).unwrap();
    assert_eq!(editor.text(), "rewritten by an agent");

    // And its next keystroke lands on the new text, not the old.
    sync.apply_update(id, U, &editor.type_text("."))
        .await
        .unwrap();
    sync.flush_all().await;
    assert_eq!(stored(&db, id).await, "rewritten by an agent.");
}

#[tokio::test]
async fn an_outside_edit_sees_text_the_editor_has_not_saved_yet() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "alpha").await;
    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" beta"))
        .await
        .unwrap();
    assert_eq!(stored(&db, id).await, "alpha", "not saved yet");

    let result = sync
        .update_text(id, U, None, |text| Ok(text.replace("beta", "gamma")))
        .await
        .unwrap();

    assert_eq!(result, "alpha gamma");
    assert_eq!(stored(&db, id).await, "alpha gamma");
}

#[tokio::test]
async fn a_refused_change_leaves_everything_alone() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "same").await;

    let err = sync
        .update_text(id, U, None, |_| Err("no".to_string()))
        .await
        .unwrap_err();
    assert!(matches!(err, SyncError::Refused(reason) if reason == "no"));
    assert_eq!(stored(&db, id).await, "same");
}

#[tokio::test]
async fn a_locked_document_refuses_changes_before_touching_the_room() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "frozen").await;
    let editor = Editor::open(&sync, id).await;
    sync.set_locked(id, true);

    let err = sync.set_text(id, U, None, "thawed").await.unwrap_err();
    assert!(matches!(err, SyncError::Locked(_)));
    let state = sync.get_state(id, U).await.unwrap();
    assert_eq!(crdt::get_text(&crdt::from_state(&state).unwrap()), "frozen");
    assert_eq!(editor.text(), "frozen");
}

#[tokio::test]
async fn a_direct_write_while_no_room_is_open_wins_on_the_next_open() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "one").await;
    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" two"))
        .await
        .unwrap();
    sync.flush_all().await;
    sync.evict_idle(Duration::ZERO);

    // Written straight to the table, as the seed does.
    FsNode::write(&db, &FsPath::new("/a.md").unwrap(), Some("replaced"), U)
        .await
        .unwrap();

    let reopened = Editor::open(&sync, id).await;
    assert_eq!(reopened.text(), "replaced");
}

#[tokio::test]
async fn write_creates_then_replaces_through_the_room() {
    let (db, sync, _events) = setup().await;
    let path = FsPath::new("/new/doc.md").unwrap();

    let id = sync.write(&path, "first", U, None).await.unwrap();
    assert_eq!(stored(&db, id).await, "first");

    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" draft"))
        .await
        .unwrap();
    let again = sync.write(&path, "second", U, None).await.unwrap();

    assert_eq!(again, id);
    assert_eq!(stored(&db, id).await, "second");
    sync.flush_all().await;
    assert_eq!(
        stored(&db, id).await,
        "second",
        "the room does not write the old text back"
    );
}

#[tokio::test]
async fn another_user_cannot_open_or_change_the_room() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "private").await;
    let stranger = Uuid::new_v4();

    assert!(matches!(
        sync.get_state(id, stranger).await,
        Err(SyncError::NotFound(_))
    ));
    Editor::open(&sync, id).await;
    assert!(matches!(
        sync.set_text(id, stranger, None, "mine now").await,
        Err(SyncError::NotFound(_))
    ));
    assert_eq!(stored(&db, id).await, "private");
}

#[tokio::test]
async fn unsaved_edits_to_a_removed_document_do_not_resurrect_it() {
    let (db, sync, _events) = setup().await;
    let id = create(&db, "/a.md", "doomed").await;
    let editor = Editor::open(&sync, id).await;
    sync.apply_update(id, U, &editor.type_text(" edit"))
        .await
        .unwrap();

    FsNode::rm(&db, &FsPath::new("/a.md").unwrap(), &Default::default(), U)
        .await
        .unwrap();

    assert_eq!(sync.flush_all().await, 0);
    assert_eq!(stored(&db, id).await, "doomed");
    assert!(matches!(
        sync.get_state(id, U).await,
        Err(SyncError::NotFound(_))
    ));
}
