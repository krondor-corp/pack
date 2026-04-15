---
name: memory tagging backend
description: Design for tagging Memories and MemoryChunks in pack, plus the extraction/indexing pipeline that feeds tag-filtered retrieval
type: design
status: partially-superseded
---

> **⚠️ Superseded in part (2026-04-14).** The shipped tag system is simpler
> than what this doc originally proposed. Read the "Shipped Design" block
> below first; the rest of the doc is kept as historical context for the
> broader pipeline (chunks, embeddings, retrieval) and should not be taken
> as authoritative for tags.
>
> **What's actually shipped** (`crates/core/src/tags/`, `crates/core/src/database/models/tag.rs`, `migrations/20260414002000_create_tag_definition.up.sql`):
>
> - **Tags are 100% user-defined.** No built-in ontology. No seeded tags.
>   `tag_definition` starts empty.
> - `Tag` is a plain newtype `struct Tag(String)`. There is no `TagKind`,
>   no `RelPrefix`, no `Flat`/`Relationship` enum split. Anything
>   syntactically valid is accepted at parse time; the registry decides
>   what actually exists.
> - **Parse rules:** non-empty, no whitespace, ≤64 chars. Mixed case and
>   symbols allowed.
> - **Validate:** `validate(&[String], &Database)` parses + dedups +
>   verifies each name is an **active** (non-archived) row in
>   `tag_definition`. Unknown tags are rejected — no auto-create.
> - **`tag_definition` columns:** `id UUID PK`, `name`, `color`,
>   `description`, `archived_at`, `created_at`, `updated_at`. No `kind`.
> - **Never hard-deleted.** `archive(id)` / `unarchive(id)` toggle
>   `archived_at`. Partial unique index on `(name) WHERE archived_at IS NULL`
>   so archiving a name frees it for re-creation.
> - **`TagDefinition` methods:** `create`, `update`, `archive`, `unarchive`,
>   `list` (active only), `list_including_archived`, `find`, `find_by_id`,
>   `exists_batch`. No `delete`.
>
> Sections below that still apply essentially as written: "Data Model §1"
> (the `fs_node.tags TEXT[]` column is still the plan — blocked on the
> `fs_node.rs` write-lease), chunking/embedding design (owned by `chunker`,
> not tagger), and tag-filtered retrieval semantics.
>
> Sections superseded: any reference to `TagKind`, `RelPrefix`,
> relationship tags (`user:<uuid>`), seeded channel/domain/behavioral
> ontology, or `list_by_kind`.

## Scope

This doc specifies the **tagging backend for Memories** and the supporting
**memory extraction pipeline** (chunking + embedding + tag-filtered search).

Out of scope, deferred to a follow-up:

- **Facts / fact extraction.** The LLM-distilled atomic-knowledge layer
  described in the level-2 design is not specified here. The pipeline
  designed below is intentionally shaped so facts can be layered on later
  without re-doing tags, chunks, or embeddings.
- **Message / asset tagging.** Same tagging primitives should eventually
  apply to other content types, but this pass locks only Memories.

## Concepts

| Term             | What it is                                                                                                    |
| ---------------- | ------------------------------------------------------------------------------------------------------------- |
| **Memory**       | An `fs_node` of type `document`. Existing today. Path-addressable markdown/ProseMirror content.               |
| **MemoryChunk**  | A contiguous section of a Memory, embedded for semantic retrieval. New table.                                 |
| **Tag**          | A short string label attached to a Memory or Chunk used for scoping retrieval (e.g. `email`, `tone`, `brand`).|
| **Ontology**     | The set of tag names recognized by the system. Platform-curated initially, user-extensible later.             |
| **Relationship tag** | A structured tag of the form `prefix:<value>`, e.g. `user:<uuid>`. See "Relationship Tags" below.         |

A Memory has tags. Its Chunks inherit the Memory's tags at indexing time and
may carry additional chunk-local tags (e.g. the extraction pipeline can add a
section-specific tag). Retrieval filters by tag set overlap.

## Data Model

Three additions on top of the existing `fs_node` schema. All use Postgres
native types; no external stores.

### 1. Extend `fs_node` with tags

```sql
ALTER TABLE fs_node
  ADD COLUMN tags TEXT[] NOT NULL DEFAULT '{}';

CREATE INDEX fs_node_tags_gin ON fs_node USING GIN (tags);
```

- Folder rows may carry tags too — cheap, useful for default-propagation
  (see "Tag Propagation"). No hard constraint.
- `TEXT[]` (not an enum) so user-defined and relationship tags fit without
  a schema migration. Validation lives in the ontology registry, not the DB.

### 2. New table: `memory_chunk`

```sql
CREATE EXTENSION IF NOT EXISTS vector;

CREATE TABLE memory_chunk (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    memory_id       UUID NOT NULL REFERENCES fs_node(id) ON DELETE CASCADE,
    position        INT NOT NULL,                    -- order within memory
    heading_path    TEXT[] NOT NULL DEFAULT '{}',    -- e.g. ['Brand Voice','Email Tone']
    content         TEXT NOT NULL,                   -- markdown serialized chunk
    tags            TEXT[] NOT NULL DEFAULT '{}',    -- inherited + chunk-local
    embedding       vector(1024),                    -- nullable until embed job runs
    embedding_model TEXT,                            -- slug; NULL iff embedding NULL
    token_count     INT,
    archived_at     TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (memory_id, position)
);

CREATE INDEX memory_chunk_memory_idx         ON memory_chunk (memory_id);
CREATE INDEX memory_chunk_tags_gin           ON memory_chunk USING GIN (tags);
CREATE INDEX memory_chunk_not_archived_idx   ON memory_chunk (memory_id) WHERE archived_at IS NULL;
CREATE INDEX memory_chunk_embedding_ivfflat  ON memory_chunk
    USING ivfflat (embedding vector_cosine_ops) WITH (lists = 100);
```

Notes:

- **Cascade delete** on `memory_id` — removing a Memory removes its chunks.
  The existing `fs_node` `rm` op is a hard delete, so cascade is correct.
- **Soft archive** via `archived_at` is retained for the update path: when a
  Memory is re-chunked, old chunks are archived rather than deleted, so any
  later "what was this doc before?" tooling (incl. facts when they land)
  has a window to reconcile. A periodic GC can hard-delete archived chunks
  older than N days.
- **`embedding_model`** pairs with the vector so we can detect and migrate
  stale rows when the model slot changes. A row with `embedding IS NULL`
  means "pending embed job." Search must filter both.
- **Vector dimension 1024** matches the spec's preferred `voyage-3`-family
  model. See "Embedding" below. If we start with `text-embedding-3-small`
  (1536) to avoid standing up Voyage on day one, this column's width changes —
  that's a migration, not a config flag. Pick one up front.

### 3. Optional table: `tag_definition` (ontology registry)

```sql
CREATE TABLE tag_definition (
    name        TEXT PRIMARY KEY,         -- 'email', 'tone', 'user:<uuid>' is NOT stored here
    kind        TEXT NOT NULL,            -- 'channel' | 'domain' | 'behavioral' | 'custom'
    description TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
```

- Holds the **flat** part of the ontology only. Relationship tags
  (`user:<uuid>`, etc.) are not rows here — their prefix is registered, their
  values are validated at write time against the referenced table.
- A minimal migration seeds the initial vocabulary:

  | Kind       | Names                                           |
  | ---------- | ----------------------------------------------- |
  | channel    | `email`, `blog`, `social`                       |
  | domain     | `tone`, `audience`, `brand`, `competitors`, `products`, `compliance` |
  | behavioral | `preferences`, `patterns`, `corrections`        |

- User-defined tags land here with `kind = 'custom'`. No UI for this in v1 —
  a future custom-skills feature writes the row.
- Rust mirrors this as a typed enum for the built-ins plus a free-form
  `Custom(String)` variant. The DB is the source of truth; the enum is a
  convenience for call sites.

Rationale for a table (instead of a pure Rust constant):

- The ontology grows: custom tags need a home.
- We want to query tags in the UI ("show me all `tone` docs") with a
  description/label, not just a string.
- Keeps validation logic (`is this a real tag?`) in one place.

## Relationship Tags

The spec opens a question about tags expressing relationships, e.g.
`user:<uuid>` to scope a memory to a specific user. Proposal:

- Encoded in the same `TEXT[]` column, format `prefix:value`.
- Recognized prefixes: `user`, `project` (future), `thread` (future).
- Validation on write:
  1. Split on first `:`.
  2. If the prefix is known, check the value exists in the referenced table
     (`users.id` for `user`, etc.).
  3. If the prefix is unknown, reject — no silent acceptance of arbitrary
     `foo:bar` tags. Keeps the space clean.
- Searchable via the same GIN index — `tags && ARRAY['user:abc123']::text[]`.
- No foreign-key enforcement at the DB level. The app enforces on write and
  a periodic audit scrubs orphans. Trying to add real FKs on array elements
  is painful and not worth the ceremony.

This gives us "scope memory to a user" and a clean extension seam for the
future without introducing a separate join table, which would double the
surface area for something that's mostly a filter.

## Tag Propagation (write-time)

Who assigns tags?

1. **User-authored** via the file UI. Editing a Memory exposes its tag set.
2. **Agent-authored** via the same write path when an agent creates a Memory
   (e.g. via a `memory-write` tool). The agent is required to pass a tag
   array; empty is allowed.
3. **Sidecar processes** (thread summaries, future) write to reserved paths
   and are responsible for setting tags appropriate to the source. E.g. a
   thread-summary writer tags with `user:<uuid>` for the thread owner and
   any tags implied by the active skill.
4. **Heuristic inheritance from path.** As a baseline, if a Memory is
   created under a reserved path prefix, default tags are applied:

   | Path prefix          | Default tags                               |
   | -------------------- | ------------------------------------------ |
   | `/.threads/<id>/*`   | `thread:<id>` (+ `user:<owner-id>`)        |
   | `/email/*`           | `email`                                    |
   | `/blog/*`            | `blog`                                     |
   | `/social/*`          | `social`                                   |

   These are **defaults applied at write time**, not dynamic derivations,
   so subsequent edits don't fight them. Moving a doc does not re-tag.

5. **Chunk-level tags** are set by the chunking pipeline. Initially, each
   chunk just inherits the parent Memory's tags verbatim. A later pass
   (post-facts) can add chunk-local tags via a lightweight classifier.
   Spec'ing that classifier is out of scope here.

This keeps v1 simple: **Memory-level tags are the source of truth; chunks
mirror them.** The infrastructure supports chunk-level differentiation so
we don't have to re-model when we want it.

## Memory Extraction Pipeline

"Extraction" in this pass means: turn a Memory into searchable
`memory_chunk` rows. No LLM-based fact synthesis — that's the next layer.

### Trigger

Every `fs_node` `write` or `mv` (on a document) enqueues a
`memory/reindex` background job keyed by `memory_id`. The job is
**debounced** by ~30s on the same key so agent edit bursts and UI autosaves
collapse into a single reindex.

Deletion (`rm`) cascades at the DB level; no job needed.

### Steps

1. **Load** the current Memory's content.
2. **Chunk** the content (see "Chunking" below).
3. **Diff** against existing (non-archived) chunks for this `memory_id`:
   - Match by `(position, content_hash)`. Unchanged chunks are left alone.
   - New/changed chunks: archive the old row (set `archived_at = now()`),
     insert a new row with `embedding IS NULL`.
4. **Embed** new rows in batch (see "Embedding").
5. **Propagate tags**: set `memory_chunk.tags = fs_node.tags` on the new
   rows (inheritance step). Chunk-local tags layered on top later.

The job is idempotent. Re-running it on an unchanged doc is a no-op past
the chunking step.

### Chunking

Rust-side, operating on the serialized markdown content of the Memory.
The ProseMirror-aware chunker is a future refinement; day-one version is
simpler and good enough.

- **Primary split**: markdown headings (`#`, `##`, `###`). Each heading
  starts a new chunk. The chunk carries the full heading stack as
  `heading_path`.
- **Soft cap** at ~500 tokens per chunk (tiktoken-r50k or the
  `tiktoken-rs` crate). A section exceeding the cap is split at paragraph
  boundaries, preserving `heading_path` on each sub-chunk.
- **Hard cap** at ~1200 tokens — if a paragraph alone exceeds this (rare,
  mostly code blocks), split at sentence boundaries via a simple regex.
- **Fallback**: unstructured docs (no headings) split into ~500-token
  windows, no overlap. The embedding model can handle cross-chunk context
  when we later adopt a contextual model; overlap would just waste budget.
- **Empty chunks skipped.** A doc that is only a heading with no body
  produces zero chunks.

Output: `Vec<RawChunk { position, heading_path, content, token_count }>`.

### Embedding

Single model slot for Memory chunks, configured globally. Options:

| Option                           | Dims | Notes                                              |
| -------------------------------- | ---- | -------------------------------------------------- |
| **`voyage-3`** (preferred)       | 1024 | Best retrieval quality; supports doc/query asymmetry |
| `voyage-context-3`               | 1024 | Drop-in once we benchmark; same dimensions         |
| `text-embedding-3-small` (OpenAI)| 1536 | Already in many stacks; no doc/query distinction   |

v1 picks **one** and writes its slug into `memory_chunk.embedding_model`.
Swapping models later = new migration + backfill job that refilters search
by `embedding_model = <current>` during the cutover window.

API surface (Rust):

```rust
// crates/core/src/ai/embedding.rs (new module)
pub trait Embedder: Send + Sync {
    fn model_slug(&self) -> &'static str;
    fn dimensions(&self) -> usize;
    async fn embed_documents(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, EmbedError>;
    async fn embed_query(&self, text: &str) -> Result<Vec<f32>, EmbedError>;
}
```

Two implementations ship: `VoyageEmbedder` and (if needed as a fallback)
`OpenAiEmbedder`. `AppState` holds a single `Arc<dyn Embedder>` chosen by
config. Search call sites use the exact same embedder instance — there is
no way to accidentally index with one model and query with another.

### Content hashing

To diff chunks cheaply, store a generated column:

```sql
ALTER TABLE memory_chunk
  ADD COLUMN content_hash TEXT GENERATED ALWAYS AS (encode(sha256(content::bytea),'hex')) STORED;

CREATE INDEX memory_chunk_memory_hash_idx ON memory_chunk (memory_id, content_hash);
```

The reindex step joins new chunks against existing rows for this
`memory_id` by `content_hash` to decide which to keep. Keeps embedding
costs down on edits that only touch a few sections.

## Retrieval

Two entry points. Both live in `crates/core/src/memory/search.rs` (new).

### 1. Semantic search over chunks

Inputs: natural-language query, optional tag filter, optional memory-id
filter, top-k.

```rust
pub struct ChunkQuery<'a> {
    pub query: &'a str,
    pub required_tags: &'a [Tag],     // all must be present (AND)
    pub any_tags: &'a [Tag],          // at least one must be present (OR)
    pub memory_id: Option<Uuid>,      // scope to a single doc
    pub limit: usize,                 // 1..=20
    pub min_similarity: f32,          // default 0.2
}
```

SQL:

```sql
SELECT id, memory_id, position, heading_path, content, tags,
       1 - (embedding <=> $1::vector) AS similarity
FROM memory_chunk
WHERE archived_at IS NULL
  AND embedding IS NOT NULL
  AND embedding_model = $2
  AND ($3::text[] = '{}' OR tags @> $3)          -- required tags
  AND ($4::text[] = '{}' OR tags && $4)          -- any tags
  AND ($5::uuid IS NULL OR memory_id = $5)
  AND 1 - (embedding <=> $1::vector) > $6
ORDER BY embedding <=> $1::vector
LIMIT $7;
```

`tags @>` is array-contains; `tags &&` is array-overlaps. Both use the GIN
index. Query embedding is produced via `Embedder::embed_query`.

### 2. Tag-only listing

No embedding call — just the tag predicates, ordered by `updated_at DESC`.
Powers the UI's "show me all `email` memories" view and the skill-scoped
pre-injection described in the level-2 doc.

BM25 / hybrid search is **explicitly deferred**. Vector-only with tag
filtering is the v1 surface; ParadeDB or a tsvector-based BM25 can be
layered on when we have real usage showing keyword-heavy queries miss.

## Rust Module Layout

```
crates/core/src/
├── ai/
│   └── embedding/            # new — Embedder trait + impls
│       ├── mod.rs
│       ├── voyage.rs
│       └── openai.rs
├── database/
│   └── models/
│       ├── fs_node.rs        # existing — add tags getter/setter
│       ├── memory_chunk.rs   # new
│       └── tag.rs            # new — Tag enum, TagDefinition model, validation
└── memory/
    ├── mod.rs
    ├── chunker.rs            # new — markdown → RawChunk[]
    ├── reindex.rs            # new — orchestrates chunk + embed + diff
    └── search.rs             # new — ChunkQuery + tag-only queries
```

Background job lives in `crates/app/src/tasks/memory/reindex.rs`
(Apalis producer + worker, mirroring the existing widget task pattern).

## Open Questions

1. **Embedding provider on day one.** `voyage-3` (1024d) vs
   `text-embedding-3-small` (1536d). Preference is Voyage for quality and
   doc/query asymmetry, but it adds a new API dependency. If we start
   OpenAI, the vector column width has to match and a later swap is a
   migration. Decide up front.
2. **ProseMirror-aware chunker.** Current Memory content in pack is
   markdown (via `fs_node.content TEXT`). If we move to a PM-JSON
   representation (per the level-2 doc), the chunker should walk the node
   tree instead of re-parsing markdown. Cheap to add later; worth
   coordinating with whoever owns the editor.
3. **Tag validation strictness.** Do we reject writes with unknown tags,
   or accept and auto-create `kind='custom'` rows? Reject-by-default is
   safer for ontology hygiene; auto-create is friendlier for agents. Lean
   reject, with a separate "register tag" endpoint.
4. **Who owns `user:<uuid>` propagation?** The write path needs to know
   the acting user to default-tag. This is straightforward from the
   session extractor for UI writes; less obvious for sidecar processes.
   Probably: an explicit `acting_user_id` parameter on the write API,
   required.
5. **Reindex job runtime.** 30s debounce is a guess. If agent workflows
   do write → immediately search, we'll need a synchronous fast-path for
   the "read my own write" case. Revisit after the first integration.
6. **Tags on folders.** Allowed by the schema; behavior TBD. Proposal:
   folder tags are inherited by descendant documents at write time (not
   at query time). A dedicated ticket can address inheritance semantics.

## Implementation Plan (suggested tickets)

1. **Schema + migrations.** `fs_node.tags`, `memory_chunk`,
   `tag_definition`. Seed the ontology. pgvector extension enabled.
2. **Tag model + validation.** `Tag` enum, `TagDefinition` model, write
   validation hook on `fs_node::write`.
3. **Embedder trait + Voyage impl** (or OpenAI, per decision above).
   Config wiring in `AppState`.
4. **Chunker.** Markdown → `RawChunk[]`. Unit tests on fixture docs.
5. **Reindex job.** Apalis task that runs chunker + embedder + diff + DB
   writes. Idempotent. Debounced.
6. **Search API.** `memory::search::chunks` + tag-only listing. SQL
   behind `query_as!` or raw `sqlx::query_as`.
7. **UI exposure.** Tag chips on the Memory editor; tag-filtered listing
   view. Minimal — full UX polish is a later ticket.

Each is a small, testable unit and leaves clean seams for the later facts
layer (which will read `memory_chunk` rows as its input stream).
