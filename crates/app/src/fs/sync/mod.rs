//! Live-editing rooms: one in-memory CRDT document per open document.
//!
//! A room is the authority on a document's text while it exists. Editors
//! send updates to it, and every other change to an existing document's text
//! (an agent edit, a restore) goes through it too, so nobody overwrites
//! anybody. The room is saved to `fs_node.content` together with its CRDT
//! state; a room that cannot be saved stays dirty and is tried again.

mod store;

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::db::Database;
use crate::fs::{Document, DocumentVersion, FsError, FsNode, FsPath, ResolveState};
use base64::Engine;
use dashmap::DashMap;
use pack_wasm::crdt;
use tokio::sync::{watch, Mutex, Notify};
use uuid::Uuid;

use crate::events::{AppEvent, DocSyncEvent, Envelope, EventBus, Scope};

const PERSIST_DEBOUNCE: Duration = Duration::from_secs(2);
const IDLE_EVICT: Duration = Duration::from_secs(300); // 5 min

struct ActiveDoc {
    doc: crdt::Doc,
    owner_id: Uuid,
    last_activity: Instant,
    /// The room holds text that is not saved yet.
    dirty: bool,
    /// The updates behind the unsaved text; becomes the version row's payload.
    update_buffer: Vec<u8>,
    last_author: Option<Uuid>,
    /// Mirrors `fs_node.locked_at IS NOT NULL`; kept fresh by
    /// [`DocSyncManager::set_locked`] when the lock procedures run.
    locked: bool,
}

#[derive(Clone)]
pub struct DocSyncManager {
    inner: Arc<Inner>,
}

struct Inner {
    docs: DashMap<Uuid, ActiveDoc>,
    db: Database,
    events: EventBus,
    persist_notify: Notify,
    /// Saves run one at a time, so two saves of one room cannot land out of
    /// order and leave the older text in the database.
    persist_lock: Mutex<()>,
}

impl DocSyncManager {
    pub fn new(db: Database, events: EventBus) -> Self {
        Self {
            inner: Arc::new(Inner {
                docs: DashMap::new(),
                db,
                events,
                persist_notify: Notify::new(),
                persist_lock: Mutex::new(()),
            }),
        }
    }

    /// The full CRDT state of a document, for an editor's initial sync.
    /// Verifies that `user_id` owns the node — cross-user access returns
    /// `NotFound` (404, not 403) to avoid leaking existence.
    pub async fn get_state(&self, node_id: Uuid, user_id: Uuid) -> Result<Vec<u8>, SyncError> {
        self.open(node_id, user_id).await?;
        let entry = self
            .inner
            .docs
            .get(&node_id)
            .ok_or(SyncError::NotFound(node_id))?;
        Ok(crdt::encode_state(&entry.doc))
    }

    /// Reflect a lock/unlock in the live room (if any) so open editor
    /// sessions are refused/admitted immediately — the DB flag alone only
    /// covers rooms loaded after the change.
    pub fn set_locked(&self, node_id: Uuid, locked: bool) {
        if let Some(mut entry) = self.inner.docs.get_mut(&node_id) {
            entry.locked = locked;
        }
    }

    /// Apply a binary update from an editor. Saved shortly afterwards by the
    /// persist loop.
    pub async fn apply_update(
        &self,
        node_id: Uuid,
        user_id: Uuid,
        update: &[u8],
    ) -> Result<(), SyncError> {
        self.open(node_id, user_id).await?;

        {
            let mut entry = self
                .inner
                .docs
                .get_mut(&node_id)
                .ok_or(SyncError::NotFound(node_id))?;
            if entry.owner_id != user_id {
                return Err(SyncError::NotFound(node_id));
            }
            if entry.locked {
                return Err(SyncError::Locked(node_id));
            }

            crdt::apply_update(&entry.doc, update).map_err(|_| SyncError::InvalidUpdate)?;

            entry.last_activity = Instant::now();
            entry.dirty = true;
            entry.update_buffer.extend_from_slice(update);
            entry.last_author = Some(user_id);
        }

        self.broadcast(node_id, user_id, update);
        self.inner.persist_notify.notify_one();

        Ok(())
    }

    /// Change a document's text through its room and save it before
    /// returning. `change` receives the room's current text, including
    /// edits not saved yet, and returns the new text or a reason to refuse.
    /// Open editors receive the change as an ordinary update.
    ///
    /// This is how anything other than an editor changes an existing
    /// document: writing `fs_node.content` directly would be overwritten by
    /// the room's next save.
    pub async fn update_text(
        &self,
        node_id: Uuid,
        user_id: Uuid,
        author: Option<Uuid>,
        change: impl FnOnce(&str) -> Result<String, String>,
    ) -> Result<String, SyncError> {
        self.open(node_id, user_id).await?;

        let (next, update) = {
            let mut entry = self
                .inner
                .docs
                .get_mut(&node_id)
                .ok_or(SyncError::NotFound(node_id))?;
            if entry.owner_id != user_id {
                return Err(SyncError::NotFound(node_id));
            }
            if entry.locked {
                return Err(SyncError::Locked(node_id));
            }

            let current = crdt::get_text(&entry.doc);
            let next = change(&current).map_err(SyncError::Refused)?;
            if next == current {
                (next, None)
            } else {
                let update = crdt::set_text(&entry.doc, &next);
                entry.last_activity = Instant::now();
                entry.dirty = true;
                entry.update_buffer.extend_from_slice(&update);
                entry.last_author = author;
                (next, Some(update))
            }
        };

        if let Some(update) = update {
            self.broadcast(node_id, user_id, &update);
        }
        self.flush(node_id).await?;

        Ok(next)
    }

    /// Replace a document's text through its room. See [`Self::update_text`].
    pub async fn set_text(
        &self,
        node_id: Uuid,
        user_id: Uuid,
        author: Option<Uuid>,
        text: &str,
    ) -> Result<(), SyncError> {
        self.update_text(node_id, user_id, author, |_| Ok(text.to_string()))
            .await
            .map(|_| ())
    }

    /// Create the document at `path`, or replace its text through its room
    /// if it exists. Returns the node id.
    pub async fn write(
        &self,
        path: &FsPath,
        content: &str,
        user_id: Uuid,
        author: Option<Uuid>,
    ) -> Result<Uuid, SyncError> {
        let resolved = FsNode::resolve(&self.inner.db, path, user_id).await?;
        if let (ResolveState::Document, Some(node)) = (resolved.state, resolved.node) {
            if node.is_locked() {
                return Err(FsError::Locked(path.to_string()).into());
            }
            self.set_text(node.id(), user_id, author, content).await?;
            return Ok(node.id());
        }

        let body = if content.is_empty() {
            None
        } else {
            Some(content)
        };
        let node = FsNode::write(&self.inner.db, path, body, user_id).await?;
        Ok(node.id())
    }

    /// Save one room now if it has unsaved text. On failure the room stays
    /// dirty, so nothing is dropped and the persist loop tries again.
    pub async fn flush(&self, node_id: Uuid) -> Result<(), SyncError> {
        struct Snapshot {
            text: String,
            state: Vec<u8>,
            updates: Vec<u8>,
            author: Option<Uuid>,
        }

        let _saving = self.inner.persist_lock.lock().await;

        let snapshot = {
            let Some(mut entry) = self.inner.docs.get_mut(&node_id) else {
                return Ok(());
            };
            if !entry.dirty {
                return Ok(());
            }
            entry.dirty = false;
            Snapshot {
                text: crdt::get_text(&entry.doc),
                state: crdt::encode_state(&entry.doc),
                updates: std::mem::take(&mut entry.update_buffer),
                author: entry.last_author,
            }
        };

        let content = if snapshot.text.is_empty() {
            None
        } else {
            Some(snapshot.text.as_str())
        };

        match store::persist(&self.inner.db, node_id, content, &snapshot.state).await {
            Ok(()) => {}
            Err(FsError::NotFound(_)) => {
                // The document was removed: there is nowhere to save to.
                self.inner.docs.remove(&node_id);
                return Err(SyncError::NotFound(node_id));
            }
            Err(e) => {
                // Put the snapshot back in front of anything typed since.
                if let Some(mut entry) = self.inner.docs.get_mut(&node_id) {
                    let mut updates = snapshot.updates;
                    updates.extend_from_slice(&entry.update_buffer);
                    entry.update_buffer = updates;
                    entry.dirty = true;
                }
                return Err(match e {
                    FsError::Locked(_) => SyncError::Locked(node_id),
                    other => SyncError::Fs(other),
                });
            }
        }

        // The version log is best-effort: the text is already saved.
        if let Err(e) = DocumentVersion::create(
            &self.inner.db,
            node_id,
            snapshot.updates,
            snapshot.text,
            snapshot.author,
        )
        .await
        {
            tracing::error!(node_id = %node_id, error = %e, "failed to write document_version");
        }

        Ok(())
    }

    /// Save every room with unsaved text. Returns how many were saved.
    pub async fn flush_all(&self) -> usize {
        let dirty: Vec<Uuid> = self
            .inner
            .docs
            .iter()
            .filter(|entry| entry.dirty)
            .map(|entry| *entry.key())
            .collect();

        let mut saved = 0;
        for node_id in dirty {
            match self.flush(node_id).await {
                Ok(()) => saved += 1,
                // Typed just before a lock landed: held until it is unlocked.
                Err(SyncError::Locked(_)) => {
                    tracing::debug!(node_id = %node_id, "sync: unsaved edits held, document is locked")
                }
                Err(SyncError::NotFound(_)) => {
                    tracing::warn!(node_id = %node_id, "sync: document removed with unsaved edits")
                }
                Err(e) => {
                    tracing::error!(node_id = %node_id, error = %e, "sync: save failed, will retry")
                }
            }
        }
        saved
    }

    /// Drop rooms nobody has touched for `idle`. A room with unsaved text is
    /// never dropped.
    pub fn evict_idle(&self, idle: Duration) {
        let now = Instant::now();
        self.inner
            .docs
            .retain(|_, room| room.dirty || now.duration_since(room.last_activity) <= idle);
    }

    /// Background loop: wait for activity, save dirty rooms, evict idle ones.
    /// Saves everything one last time when `shutdown_rx` fires.
    pub async fn run_persist_loop(&self, mut shutdown_rx: watch::Receiver<()>) {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    tracing::info!("sync: shutdown received, saving dirty docs");
                    let saved = self.flush_all().await;
                    tracing::info!(count = saved, "sync: final save complete");
                    return;
                }
                _ = self.inner.persist_notify.notified() => {
                    tokio::time::sleep(PERSIST_DEBOUNCE).await;
                }
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            }

            self.flush_all().await;
            self.evict_idle(IDLE_EVICT);
        }
    }

    /// Make sure a room exists for the document, checking ownership.
    async fn open(&self, node_id: Uuid, user_id: Uuid) -> Result<(), SyncError> {
        if let Some(entry) = self.inner.docs.get(&node_id) {
            if entry.owner_id != user_id {
                return Err(SyncError::NotFound(node_id));
            }
            return Ok(());
        }

        let node = match Document::by_id(&self.inner.db, node_id).await {
            Ok(node) => node,
            Err(FsError::NotFound(_)) | Err(FsError::NotADocument(_)) => {
                return Err(SyncError::NotFound(node_id))
            }
            Err(e) => return Err(e.into()),
        };
        if node.user_id() != user_id {
            return Err(SyncError::NotFound(node_id));
        }

        let doc = self.rebuild(node_id, node.content()).await?;

        // `or_insert`: if another request opened the room meanwhile, keep
        // theirs — it may already hold an update.
        self.inner.docs.entry(node_id).or_insert(ActiveDoc {
            doc,
            owner_id: node.user_id(),
            last_activity: Instant::now(),
            dirty: false,
            update_buffer: Vec::new(),
            last_author: None,
            locked: node.is_locked(),
        });

        Ok(())
    }

    /// Build a room's document from the stored CRDT state, so it continues
    /// the history that editors with the document open already hold.
    async fn rebuild(&self, node_id: Uuid, content: &str) -> Result<crdt::Doc, SyncError> {
        let db = &self.inner.db;

        if let Some(doc) = self.stored_doc(node_id).await? {
            return self.reconcile(node_id, doc, content).await;
        }

        // Never opened (or unreadable state): start a history and store it
        // before anyone sees it.
        let fresh = crdt::new_doc(Some(content));
        store::store_state_if_absent(db, node_id, &crdt::encode_state(&fresh))
            .await
            .map_err(FsError::from)?;
        match self.stored_doc(node_id).await? {
            Some(doc) => self.reconcile(node_id, doc, content).await,
            None => {
                store::store_state(&**db, node_id, &crdt::encode_state(&fresh))
                    .await
                    .map_err(FsError::from)?;
                Ok(fresh)
            }
        }
    }

    async fn stored_doc(&self, node_id: Uuid) -> Result<Option<crdt::Doc>, SyncError> {
        let state = store::load_state(&self.inner.db, node_id)
            .await
            .map_err(FsError::from)?;
        Ok(state.and_then(|bytes| match crdt::from_state(&bytes) {
            Ok(doc) => Some(doc),
            Err(e) => {
                tracing::error!(node_id = %node_id, error = %e, "sync: stored CRDT state is unreadable");
                None
            }
        }))
    }

    /// If the content was written without the room (a direct
    /// `FsNode::write`), the content wins: apply it to the stored history as
    /// one more edit and store the result.
    async fn reconcile(
        &self,
        node_id: Uuid,
        doc: crdt::Doc,
        content: &str,
    ) -> Result<crdt::Doc, SyncError> {
        if crdt::get_text(&doc) != content {
            crdt::set_text(&doc, content);
            store::store_state(&*self.inner.db, node_id, &crdt::encode_state(&doc))
                .await
                .map_err(FsError::from)?;
        }
        Ok(doc)
    }

    fn broadcast(&self, node_id: Uuid, owner_id: Uuid, update: &[u8]) {
        let data = base64::engine::general_purpose::STANDARD.encode(update);
        self.inner.events.publish(Envelope {
            scope: Scope::User(owner_id),
            event: AppEvent::DocSync(DocSyncEvent::Update { node_id, data }),
        });
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("document not found: {0}")]
    NotFound(Uuid),
    #[error("document is locked: {0}")]
    Locked(Uuid),
    #[error("invalid update bytes")]
    InvalidUpdate,
    /// The caller's own change function declined; the message is theirs.
    #[error("{0}")]
    Refused(String),
    #[error(transparent)]
    Fs(#[from] FsError),
}
