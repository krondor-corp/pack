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

A document's chunks are embedded together via Voyage's contextualized-embeddings API (`voyage-context-3` by default), so each vector carries the rest of the document as context. Vectors are written to `document_chunk.embedding` (pgvector column, NULL until the vector step runs) with the model name beside them in `embedding_model`. At startup, documents whose live vectors came from a different model go back into the embedding backlog.

## Archival, not replacement

A re-cut doesn't overwrite the prior chunks in place — it writes a new set of rows and stamps the old set with `archived_at`, in one transaction. Reasons:

- A read mid-index never sees a partial doc.
- History is debuggable: you can inspect what the retriever saw last hour.
- A late-arriving agent that grabbed an old chunk ID doesn't blow up; it sees archived content.

Orphaned archives (`fs_node_id IS NULL`, source doc deleted) exist for a grace period so in-flight readers survive the delete. A sweeper (`document_chunk::sweep_archived`) purges them on a schedule.

## Retrieval

The ⌘K palette and the `search_documents` procedure hit the same **hybrid** query (`fs/search.rs`): a BM25 lexical arm (pg_search's `|||` match over `content`) and a vector arm (embed the question, `ORDER BY embedding <=>`), fused with reciprocal rank fusion and normalized so 1.0 = top-ranked by both arms. Both arms filter `archived_at IS NULL` and scope by owner. Chunks without a vector yet are found by the lexical arm only, and if the question cannot be embedded the search runs lexically instead of failing. The lexical CTE is the only pg_search-specific SQL — swappable for `ts_rank` if pg_search ever becomes untenable.

## What you see

- **Chunks tab** on any document: the live chunk set, plus archived chunks for that doc.
- **Palette results** (⌘K): ranked chunks with snippet + heading breadcrumb; `Enter` opens the source doc.
- **Agent retrieval**: MCP clients calling the `search` tool get the same chunk rows, heading paths included.

## Configuration

- **Quiet period, tick, page size** — constants (`DrainConfig`, `tasks/index_drain`); not yet tunable at runtime.
- **Embedding model / key** — env (`VOYAGE_EMBEDDING_MODEL`, `VOYAGE_API_KEY` — see `crates/app/src/config.rs`).
- **Chunk size target** — constant in the chunker.

Tuning these is a future ergonomic task, not a current one.
