//! `ChunkAndEmbedTask` — rebuild the `document_chunk` rows for a single
//! `fs_node` document.
//!
//! Flow:
//! 1. Load the fs_node. If missing or not a document, archive any prior chunks and stop.
//! 2. Chunk the markdown content via `crate::fs::chunks::chunking::chunk_markdown`.
//! 3. Hash each new chunk and look it up in the existing live chunks — matches
//!    keep their embedding (just update `position`), misses go to Voyage.
//! 4. In a transaction: soft-archive chunks whose hash is no longer live,
//!    upsert reused chunks, insert fresh chunks.

use std::collections::HashMap;

use crate::fs::chunks::chunking::chunk_markdown;
use crate::fs::chunks::DocumentChunk;
use crate::fs::{FsError, FsNode, FsNodeType};
use apalis::prelude::*;
use apalis_postgres::PostgresStorage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::Database;
use crate::fs::search::{Ai, EmbedError};
use crate::tasks::{Task, TaskContext};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkAndEmbedTask {
    pub fs_node_id: Uuid,
}

impl ChunkAndEmbedTask {
    pub fn new(fs_node_id: Uuid) -> Self {
        Self { fs_node_id }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ChunkEmbedError {
    #[error("fs_node load failed: {0}")]
    Load(#[from] FsError),
    #[error("embedding failed: {0}")]
    Embed(#[from] EmbedError),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

impl Task for ChunkAndEmbedTask {
    const WORKER_NAME: &'static str = "chunk_embed";

    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor {
        let pool = (*ctx.db).clone();
        let ai = ctx.ai.clone();
        let db = ctx.db.clone();
        monitor.register(move |_| {
            let storage: PostgresStorage<ChunkAndEmbedTask> = PostgresStorage::new(&pool);
            WorkerBuilder::new(Self::WORKER_NAME)
                .backend(storage)
                .data(ai.clone())
                .data(db.clone())
                .build(run)
        })
    }

    async fn push(self, db: &Database) -> Result<(), anyhow::Error> {
        let mut storage: PostgresStorage<ChunkAndEmbedTask> = PostgresStorage::new(db);
        storage.push(self).await?;
        Ok(())
    }
}

async fn run(
    task: ChunkAndEmbedTask,
    ai: Data<Ai>,
    db: Data<Database>,
) -> Result<(), ChunkEmbedError> {
    execute(task.fs_node_id, &ai, &db).await.inspect_err(|e| {
        tracing::error!(fs_node_id = %task.fs_node_id, error = %e, "chunk_embed task failed");
    })
}

/// SHA-256 of `heading_path.join("\n") || "\0" || content` — must match the
/// backfill expression in 20260414110000_add_document_chunk_content_hash.up.sql.
pub fn chunk_content_hash(heading_path: &[String], content: &str) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(heading_path.join("\n").as_bytes());
    hasher.update(b"\x1F");
    hasher.update(content.as_bytes());
    hasher.finalize().to_vec()
}

async fn execute(fs_node_id: Uuid, ai: &Ai, db: &Database) -> Result<(), ChunkEmbedError> {
    let node = match FsNode::cat_by_id(db, fs_node_id).await {
        Ok(n) => n,
        Err(FsError::NotFound(_)) => {
            archive_all(db, fs_node_id).await?;
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };

    if node.node_type() != FsNodeType::Document {
        archive_all(db, fs_node_id).await?;
        return Ok(());
    }

    let source = node.content().unwrap_or("");
    let new_chunks = chunk_markdown(source);

    if new_chunks.is_empty() {
        archive_all(db, fs_node_id).await?;
        return Ok(());
    }

    let new_hashes: Vec<Vec<u8>> = new_chunks
        .iter()
        .map(|c| chunk_content_hash(&c.heading_path, &c.content))
        .collect();

    let existing = DocumentChunk::live_for_node(db, fs_node_id).await?;

    let mut existing_by_hash: HashMap<Vec<u8>, DocumentChunk> = HashMap::new();
    for row in existing {
        existing_by_hash.insert(row.content_hash().to_vec(), row);
    }

    let mut fresh_indexes: Vec<usize> = Vec::new();
    for (i, hash) in new_hashes.iter().enumerate() {
        if !existing_by_hash.contains_key(hash) {
            fresh_indexes.push(i);
        }
    }

    let fresh_vectors: Vec<Vec<f32>> = if fresh_indexes.is_empty() {
        Vec::new()
    } else {
        let texts: Vec<String> = fresh_indexes
            .iter()
            .map(|&i| new_chunks[i].content.clone())
            .collect();
        ai.embedder.embed_document(&texts).await?
    };
    let mut fresh_iter = fresh_indexes.into_iter().zip(fresh_vectors);
    let mut next_fresh = fresh_iter.next();

    let mut tx = db.begin().await?;

    DocumentChunk::archive_for_node(&mut *tx, fs_node_id).await?;

    let mut reused = 0usize;
    let mut fresh_count = 0usize;

    for (i, chunk) in new_chunks.iter().enumerate() {
        let hash = &new_hashes[i];

        let is_fresh = next_fresh.as_ref().is_some_and(|(fi, _)| *fi == i);
        if is_fresh {
            let (_, vector) = next_fresh.take().expect("just checked");
            next_fresh = fresh_iter.next();
            DocumentChunk::insert_fresh(&mut *tx, fs_node_id, chunk, hash, &vector).await?;
            fresh_count += 1;
        } else {
            let existing = existing_by_hash
                .get(hash)
                .expect("existing entry for matched hash");
            DocumentChunk::insert_reused(
                &mut *tx,
                fs_node_id,
                chunk,
                hash,
                existing.embedding(),
                *existing.created_at(),
            )
            .await?;
            reused += 1;
        }
    }

    tx.commit().await?;

    tracing::info!(
        %fs_node_id,
        chunk_count = new_chunks.len(),
        reused,
        fresh = fresh_count,
        "chunk_embed task complete"
    );
    Ok(())
}

async fn archive_all(db: &Database, fs_node_id: Uuid) -> Result<(), ChunkEmbedError> {
    DocumentChunk::archive_for_node(&**db, fs_node_id).await?;
    Ok(())
}
