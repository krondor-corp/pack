# Chunk Archival — design notes

Written by worker `cleanup` while waiting for orchestrator scope ruling. Scope: archive indexed `document_chunk` rows when their source `fs_node` changes or is deleted, with an eye toward diff/CRDT-based optimization of the embedding pipeline.

## Current state (post-T-001)

**Storage.** `document_chunk` has a soft-archive column:

```sql
document_chunk (
  id, fs_node_id UUID REFERENCES fs_node(id) ON DELETE CASCADE,
  position, heading_path, content, embedding vector(1024),
  archived_at TIMESTAMPTZ,   -- null = live, set = archived
  created_at
)
-- index idx_document_chunk_fs_node_live WHERE archived_at IS NULL
-- hnsw index over embedding
```

**Archive-on-change.** `crates/app/src/tasks/chunk_embed/task.rs::execute` runs per fs_node write via a 30s debounce. In one transaction it:
1. `UPDATE document_chunk SET archived_at = NOW() WHERE fs_node_id = $1 AND archived_at IS NULL`
2. Inserts the freshly-embedded chunk set.

Every chunk is archived + re-embedded on every write. For a two-character edit in one paragraph, the whole document is re-chunked and every section re-sent to Voyage. Not wrong, just wasteful.

**Archive-on-delete.** The FK is `ON DELETE CASCADE`. `FsNode::rm` (`crates/core/src/database/models/fs_node.rs:447`) issues `DELETE FROM fs_node`, so chunks are **hard-deleted**, not archived. No row remains with `archived_at` set.

**Archive-on-move.** `FsNode::mv` (`fs_node.rs:490`) updates the path column only; the fs_node id is stable, so chunks stay attached automatically. `heading_path` in existing chunks is not affected by an fs path change (it's Markdown heading structure, unrelated to the filesystem path). No work required unless we later decide to re-embed on rename for some semantic reason (we shouldn't — content hasn't changed).

## Problem statement

1. **Delete inconsistency.** Source-document changes leave a soft-archived audit trail; deletes leave nothing. If we ever want "undo delete" or "what chunks used to exist for this now-gone doc," we can't. We either:
   - Change the FK to `ON DELETE SET NULL` so CASCADE becomes a nullification of fs_node_id (breaks the FK semantics — fs_node_id becomes optional), or
   - Drop CASCADE entirely and add a pre-delete hook in `FsNode::rm` that runs `UPDATE document_chunk SET archived_at = NOW() WHERE fs_node_id = $1 AND archived_at IS NULL` inside the rm transaction, then lets the FK cascade delete only live rows (there are none left), or
   - Drop CASCADE, keep fs_node_id NOT NULL, and make the pre-delete hook archive AND preserve the fs_node row via a separate tombstone. Overkill.
   
   Recommended: **pre-delete hook in `FsNode::rm`, keep `fs_node_id NOT NULL` and FK, change CASCADE to no action or RESTRICT so we're forced to handle archival explicitly**. This requires a schema change (chunker's migration) — flag as a coordination item.

2. **Re-embed waste.** Every write re-embeds every chunk. Voyage charges per token; HNSW index churns. For typical editing (append a paragraph, fix a typo) only one or two chunks actually change.

## Diff-based incremental archival

Treat chunking as producing a **set of content-addressed chunks**. On rebuild:

```
let existing = SELECT id, position, heading_path, content FROM document_chunk
               WHERE fs_node_id = $1 AND archived_at IS NULL;
let new_chunks = chunk_markdown(content);

let existing_by_hash: HashMap<Blake3, ExistingRow> =
    existing.iter().map(|r| (blake3(r.content, r.heading_path), r)).collect();
let new_by_hash: HashMap<Blake3, &Chunk> =
    new_chunks.iter().map(|c| (blake3(c.content, c.heading_path), c)).collect();

// 1. Archive existing chunks that have no hash match in the new set.
let to_archive: Vec<Uuid> = existing.iter()
    .filter(|r| !new_by_hash.contains_key(&hash(r)))
    .map(|r| r.id).collect();

// 2. Chunks present in both: may need a position update (if structure shifted) but no re-embed.
//    UPDATE document_chunk SET position = $new_pos WHERE id = $existing_id
//    (only if position differs)

// 3. Chunks only in the new set: embed + insert (new embedding, new row).
let to_embed: Vec<&Chunk> = new_chunks.iter()
    .filter(|c| !existing_by_hash.contains_key(&hash(c)))
    .collect();
```

Wins: only changed chunks hit Voyage; archive_at rows accumulate only on genuine edits; HNSW only indexes new embeddings. The transaction remains atomic.

Caveats:
- **Contextual embeddings.** Voyage `voyage-context-3` conditions each chunk's vector on its siblings ("all sibling chunks passed together"). Strictly speaking, if sibling set changes, unchanged chunks have a stale-context embedding. For ANN search this matters little — the contextual signal is a minor perturbation. Acceptable. We could schedule a low-priority "refresh embeddings" job later if quality degrades.
- **Hashing.** `blake3(heading_path_joined + "\n" + content)` is cheap and deterministic. 32-byte fingerprint; can live in-memory, no schema change needed. If we want it persistent for faster diffing, add a `content_hash bytea` column in a future migration (not urgent).
- **Structural shifts.** If a user inserts a new H2 before an existing one, all following chunks shift position but their content is identical. Position-only update avoids re-embed. The hash-match loop handles this correctly.

### Boundary stability: content-defined chunking inside oversized sections

Hashing alone preserves chunks only where boundaries happen to align across versions. Heading splits do align naturally (insert inside §3 → §1/§2/§4 boundaries are unchanged). But the current chunker's sub-split for sections >800 tok walks *sentence positions* — add one sentence at the top of a long section and every subsequent sub-chunk shifts one sentence over, so the hash changes on every sub-chunk even though the content is identical. The diff loop then archives and re-embeds the whole tail.

Rolling-hash / content-defined chunking (Rabin, or the faster Gear hashing used by FastCDC) fixes this. The boundary is picked where a rolling hash over the content hits a magic bitmask — boundaries move with the content, not with positions. Insert K units near the top, only the chunk overlapping the insertion (and usually at most one neighbor) changes; all other chunks keep identical boundaries and identical hashes.

Recommended layering:

1. **Keep heading boundaries as forced cuts.** Semantic, stable, and already what the chunker does. CDC doesn't replace the heading tree — it operates within sections.
2. **Sentence-granularity CDC inside sections >800 tok.** Rolling hash walks sentence-by-sentence (not byte-by-byte), so cuts still land on natural-language boundaries. Parameters: min chunk ≈ 200 tok, target ≈ 500 tok, max ≈ 800 tok — FastCDC's normalized-chunking approach tightens the distribution.
3. **Pure-CDC fallback for heading-less docs.** When the whole document has no headings, replace the current word-count 500-tok fallback with CDC. This is the case where CDC's stability win is largest — today the heading-less fallback has no stable anchors at all.

Hash choice for the rolling step: Gear hashing (FastCDC). Simpler and ~3× faster than classic Rabin, equivalent boundary quality for our sizes. blake3 stays as the chunk *identity* hash (once CDC has picked boundaries, blake3 identifies the chunk contents for the diff loop). Rolling hash and identity hash have different jobs; keep both.

Cost: rust crates like `fastcdc` exist; integration is a few hundred lines in the chunker. No schema change.

Owner note: this optimization lives inside chunker's embed task (`chunk_embed/task.rs`) and the chunker itself (`crates/core/src/ai/chunking.rs`), so **chunker would implement it**. Cleanup's role is the research + pushing the idea, not the code.

## CRDT pairing (speculative)

`research/crdt-sync-editing.md` proposes live document sync via yrs CRDT updates, with debounced flat-markdown persistence to pg-fs. Interactions with chunking:

1. **Triggering.** Today, chunking is triggered by the debounced pg-fs write (30s quiet period). With CRDT sync, pg-fs writes will already be debounced at ~2s. We don't want every 2s write to re-trigger chunking; the existing 30s enqueue debounce handles that.
2. **Change locality.** yrs updates carry structural deltas — we know which text ranges changed. In principle, we could map CRDT deltas to heading paths and only re-chunk the affected subtree. In practice this is expensive to wire (needs Markdown AST ↔ yrs position mapping) and the diff-based approach above captures most of the benefit at the chunk level with none of that complexity. **Recommend: do not plumb CRDT deltas into chunking. Let the chunker diff chunks post-hoc.**
3. **Opportunity.** If we ever move editing to ProseMirror-native yrs (open question in that doc), we could chunk the ProseMirror tree directly and avoid reparsing Markdown. Noted; not now.

Conclusion: CRDT sync and chunking are usefully independent. Chunking reads from pg-fs flat content. The diff-based optimization is the right lever; CRDT integration is not.

## Recommended work order

1. **Decide delete semantics.** Hook in `FsNode::rm` vs. keep hard-delete. Requires chunker's blessing (touches their migration if FK changes).
2. **Implement delete hook.** Cleanup's task module writes a helper `archive_chunks_for_node(tx, fs_node_id)` and calls it inside the `rm` transaction (or exposes an Apalis task that runs pre-delete — transactional hook is cleaner and avoids race).
3. **(Chunker-owned)** Diff-based incremental archival inside `chunk_embed/task.rs`. Cleanup files a task proposal; chunker claims.
4. **(Deferred)** Retention sweeper — DELETE archived rows older than N days. Only useful once archive volume is a real concern.

## Open questions for the orchestrator

- Does cleanup own archival-on-change (path A) or only archival-on-delete + diff research (path B)? Recommend B — see inbox message `20260414T025620Z-cleanup-join-and-scope-question.md`.
- Who owns the migration change if we drop CASCADE? Chunker (author of the current migration) is the logical owner; cleanup could draft the SQL inside a new migration file in its own scope to avoid editing chunker's file.
- Retention window for archived rows: open. Not blocking — defer.
