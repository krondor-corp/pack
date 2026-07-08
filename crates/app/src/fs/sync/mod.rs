use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::db::Database;
use crate::fs::{Document, DocumentVersion, FsNode};
use base64::Engine;
use dashmap::DashMap;
use tokio::sync::{watch, Notify};
use uuid::Uuid;

use crate::events::{AppEvent, DocSyncEvent, Envelope, EventBus, Scope};
use crate::tasks::TaskProducer;

const PERSIST_DEBOUNCE: Duration = Duration::from_secs(2);
const IDLE_EVICT: Duration = Duration::from_secs(300); // 5 min

struct ActiveDoc {
    doc: pack_wasm::crdt::Doc,
    owner_id: Uuid,
    last_activity: Instant,
    dirty: bool,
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
    tasks: TaskProducer,
    persist_notify: Notify,
}

impl DocSyncManager {
    pub fn new(db: Database, events: EventBus, tasks: TaskProducer) -> Self {
        Self {
            inner: Arc::new(Inner {
                docs: DashMap::new(),
                db,
                events,
                tasks,
                persist_notify: Notify::new(),
            }),
        }
    }

    /// Load or get the active doc by node ID. Returns the full state as bytes.
    /// Verifies that `user_id` owns the node — cross-user access returns
    /// `NotFound` (404, not 403) to avoid leaking existence.
    pub async fn load(&self, node_id: Uuid, user_id: Uuid) -> Result<Vec<u8>, SyncError> {
        if let Some(entry) = self.inner.docs.get(&node_id) {
            if entry.owner_id != user_id {
                return Err(SyncError::NotFound(node_id));
            }
            return Ok(pack_wasm::crdt::encode_state(&entry.doc));
        }

        let node = Document::by_id(&self.inner.db, node_id)
            .await
            .map_err(|e| SyncError::Fs(e.to_string()))?;

        if node.user_id() != user_id {
            return Err(SyncError::NotFound(node_id));
        }

        let owner_id = node.user_id();
        let doc = pack_wasm::crdt::new_doc(Some(node.content()));
        let state = pack_wasm::crdt::encode_state(&doc);

        self.inner.docs.insert(
            node_id,
            ActiveDoc {
                doc,
                owner_id,
                last_activity: Instant::now(),
                dirty: false,
                update_buffer: Vec::new(),
                last_author: None,
                locked: node.is_locked(),
            },
        );

        Ok(state)
    }

    /// Reflect a lock/unlock in the live room (if any) so open editor
    /// sessions are refused/admitted immediately — the DB flag alone only
    /// covers rooms loaded after the change.
    pub fn set_locked(&self, node_id: Uuid, locked: bool) {
        if let Some(mut entry) = self.inner.docs.get_mut(&node_id) {
            entry.locked = locked;
        }
    }

    /// Apply a binary update from a client.
    pub async fn apply_update(
        &self,
        node_id: Uuid,
        user_id: Uuid,
        update: &[u8],
    ) -> Result<(), SyncError> {
        if !self.inner.docs.contains_key(&node_id) {
            self.load(node_id, user_id).await?;
        }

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

        pack_wasm::crdt::apply_update(&entry.doc, update).map_err(|_| SyncError::InvalidUpdate)?;

        entry.last_activity = Instant::now();
        entry.dirty = true;
        entry.update_buffer.extend_from_slice(update);
        entry.last_author = Some(user_id);

        let b64 = base64::engine::general_purpose::STANDARD.encode(update);
        self.inner.events.publish(Envelope {
            scope: Scope::User(user_id),
            event: AppEvent::DocSync(DocSyncEvent::Update { node_id, data: b64 }),
        });

        self.inner.persist_notify.notify_one();

        Ok(())
    }

    /// Get the full state for initial sync.
    pub async fn get_state(&self, node_id: Uuid, user_id: Uuid) -> Result<Vec<u8>, SyncError> {
        self.load(node_id, user_id).await
    }

    /// Swap the in-memory doc for `node_id` to one whose text equals `text`.
    /// Produces a synthetic yrs update capturing the replacement; callers
    /// (e.g. restore) use this update as the version row's payload.
    ///
    /// If there's no active room the text is simply returned as the update
    /// payload — the next `load` will rebuild from the pg-fs content.
    pub fn swap_text(&self, node_id: Uuid, text: &str) -> Vec<u8> {
        if let Some(mut entry) = self.inner.docs.get_mut(&node_id) {
            let update = pack_wasm::crdt::set_text(&entry.doc, text);
            entry.update_buffer.clear();
            entry.dirty = false;
            entry.last_activity = Instant::now();
            update
        } else {
            let fresh = pack_wasm::crdt::new_doc(Some(text));
            pack_wasm::crdt::encode_state(&fresh)
        }
    }

    /// Background loop: wait for activity, persist dirty docs, evict idle rooms.
    /// Drains all dirty docs one last time when `shutdown_rx` fires.
    pub async fn run_persist_loop(&self, mut shutdown_rx: watch::Receiver<()>) {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    tracing::info!("sync: shutdown received, draining dirty docs");
                    let drained = self.persist_dirty().await;
                    tracing::info!(count = drained, "sync: final drain complete");
                    return;
                }
                _ = self.inner.persist_notify.notified() => {
                    tokio::time::sleep(PERSIST_DEBOUNCE).await;
                }
                _ = tokio::time::sleep(Duration::from_secs(30)) => {}
            }

            self.persist_dirty().await;
            self.evict_idle();
        }
    }

    /// Persist all dirty docs: write one `document_version` row per doc,
    /// update `fs_node.content`, enqueue chunk+embed. Returns the count
    /// of docs that were written.
    async fn persist_dirty(&self) -> usize {
        struct ToPersist {
            node_id: Uuid,
            text: String,
            updates: Vec<u8>,
            author: Option<Uuid>,
        }

        let mut batch: Vec<ToPersist> = Vec::new();

        for mut entry in self.inner.docs.iter_mut() {
            if !entry.dirty {
                continue;
            }
            let text = pack_wasm::crdt::get_text(&entry.doc);
            let updates = std::mem::take(&mut entry.update_buffer);
            let author = entry.last_author;
            batch.push(ToPersist {
                node_id: *entry.key(),
                text,
                updates,
                author,
            });
            entry.dirty = false;
        }

        let count = batch.len();

        for item in batch {
            match DocumentVersion::create(
                &self.inner.db,
                item.node_id,
                item.updates,
                item.text.clone(),
                item.author,
            )
            .await
            {
                Ok(v) => {
                    tracing::debug!(
                        node_id = %item.node_id,
                        seq = v.seq,
                        "document version written"
                    );
                }
                Err(e) => {
                    tracing::error!(
                        node_id = %item.node_id,
                        error = %e,
                        "failed to write document_version; fs_node.content still updated"
                    );
                }
            }

            let content_opt = if item.text.is_empty() {
                None
            } else {
                Some(item.text.as_str())
            };
            if let Err(e) = FsNode::write_by_id(&self.inner.db, item.node_id, content_opt).await {
                tracing::error!(node_id = %item.node_id, error = %e, "failed to persist doc");
                continue;
            }

            self.inner.tasks.enqueue_chunk_embed(item.node_id);
        }

        count
    }

    fn evict_idle(&self) {
        let now = Instant::now();
        let mut to_remove = Vec::new();

        for entry in self.inner.docs.iter() {
            if now.duration_since(entry.last_activity) > IDLE_EVICT && !entry.dirty {
                to_remove.push(*entry.key());
            }
        }

        for id in to_remove {
            self.inner.docs.remove(&id);
            tracing::debug!(node_id = %id, "evicted idle doc");
        }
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
    #[error("filesystem error: {0}")]
    Fs(String),
}
