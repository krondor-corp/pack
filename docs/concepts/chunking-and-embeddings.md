# Chunking and embeddings

How a Markdown document becomes something the retriever can find.

## The pipeline

```
save  →  debounce  →  chunk  →  embed  →  write chunks  →  archive old
```

One background task (`ChunkAndEmbedTask`, see `crates/app/src/tasks/`) runs the whole thing. It's enqueued whenever a document is written — from the editor autosave, the CRDT flush, a restore, or an MCP write tool.

## Debounce

Edits are bursty. Typing a paragraph fires a dozen saves in a few seconds. Chunking and embedding every one would waste compute and spam the retriever with short-lived chunks.

The task runs ~30 seconds after the last enqueue. Apalis job deduplication coalesces overlapping enqueues per `fs_node_id`, so the practical behavior is "chunk the document 30 seconds after the last typing burst".

You'll see this in the UI: the Chunks tab says "Rebuilds ~30s after the last edit."

## Chunking

Markdown-aware, heading-path-preserving. The chunker walks the document's heading tree and emits chunks that:

- Stay under a token budget (rough, word-count based).
- Carry their full heading path as context (`["Architecture", "Runtime", "Service trait"]`).
- Prefer heading-aligned boundaries; split long prose inside a heading when needed.

Each chunk knows its position in the document and its heading path. This matters because retrieval-time prompts can reconstruct "where in the document is this?" without re-opening the source.

## Embedding

Chunks are embedded in batch via Voyage's contextualized-embeddings API (`voyage-context-3` by default). Vectors are written to `document_chunk.embedding` (pgvector column).

## Archival, not replacement

A re-embed doesn't overwrite the prior chunks in place — it writes a new set of rows and stamps the old set with `archived_at`. Reasons:

- A read mid-embed never sees a partial doc.
- History is debuggable: you can inspect what the retriever saw last hour.
- A late-arriving agent that grabbed an old chunk ID doesn't blow up; it sees archived content.

Orphaned archives (`fs_node_id IS NULL`, source doc deleted) exist for a grace period so in-flight readers survive the delete. A sweeper (`document_chunk::sweep_archived`) purges them on a schedule.

## Retrieval

`/search` and the `search` MCP tool both hit the same query: embed the question, `ORDER BY embedding <=> :q LIMIT k`, with a filter on `archived_at IS NULL`. The results are `document_chunk` rows; both surfaces render them with their heading path for context.

## What you see

- **Chunks tab** on any document: the live chunk set, plus archived chunks for that doc.
- **`/search` results**: one row per matching chunk; click to open the source doc at the right heading.
- **Agent retrieval**: MCP clients calling the `search` tool get the same chunk rows, heading paths included.

## Configuration

- **Debounce window** — constant in the task; not yet tunable at runtime.
- **Embedding model / key** — env (`VOYAGE_EMBEDDING_MODEL`, `VOYAGE_API_KEY` — see `crates/app/src/config.rs`).
- **Chunk size target** — constant in the chunker.

Tuning these is a future ergonomic task, not a current one.
