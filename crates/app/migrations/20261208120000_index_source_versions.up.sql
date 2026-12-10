-- Indexing state moves onto the document row.
--
-- `source_version` fingerprints the content a document's chunks are cut
-- from. The drain copies it into `indexed_source_version` when it commits a
-- chunk generation, and into `embedded_source_version` when it commits that
-- generation's vectors. A document is pending while a pointer differs from
-- what it points at, so "what needs indexing" is a partial index, not a job
-- queue: nothing on a write path enqueues anything.

-- A generated column, not a trigger: the table is small, so the rewrite is
-- cheap, and Postgres keeps it current with no code to maintain. Folders get
-- NULL and so can never be pending.
ALTER TABLE fs_node
    ADD COLUMN source_version TEXT GENERATED ALWAYS AS (
        CASE WHEN type = 'document' THEN md5(coalesce(content, '')) END
    ) STORED,
    ADD COLUMN indexed_source_version  TEXT,
    ADD COLUMN indexed_at              TIMESTAMPTZ,
    ADD COLUMN embedded_source_version TEXT,
    ADD COLUMN embedded_at             TIMESTAMPTZ,
    -- Embedding failures back off per document and stay visible.
    ADD COLUMN embed_error             TEXT,
    ADD COLUMN embed_attempts          INT NOT NULL DEFAULT 0,
    ADD COLUMN embed_retry_at          TIMESTAMPTZ;

-- The two backlogs.
CREATE INDEX fs_node_text_backlog ON fs_node (id)
    WHERE indexed_source_version IS DISTINCT FROM source_version;
CREATE INDEX fs_node_embedding_backlog ON fs_node (id)
    WHERE embedded_source_version IS DISTINCT FROM indexed_source_version;

-- `updated_at` means "the user's document changed". The drain's pointer
-- stamps are writes to the same row and must not move it, so the trigger now
-- fires only when a user-owned column changes.
DROP TRIGGER fs_node_updated_at ON fs_node;
CREATE TRIGGER fs_node_updated_at
    BEFORE UPDATE ON fs_node
    FOR EACH ROW
    WHEN (
        (OLD.path, OLD.type, OLD.content, OLD.locked_at)
        IS DISTINCT FROM
        (NEW.path, NEW.type, NEW.content, NEW.locked_at)
    )
    EXECUTE FUNCTION fs_node_set_updated_at();

-- Chunks: text lands first, vectors follow.
ALTER TABLE document_chunk
    ALTER COLUMN embedding DROP NOT NULL,
    ADD COLUMN embedding_model TEXT,
    ADD COLUMN embedded_at     TIMESTAMPTZ;

-- Per-chunk embedding reuse is gone: a contextual model embeds a generation
-- together, so a chunk's vector is only valid beside its siblings.
DROP INDEX idx_document_chunk_node_hash_live;
ALTER TABLE document_chunk DROP COLUMN content_hash;

-- One live generation per document. Retire anything that would violate
-- that before the index enforces it: live rows whose document is gone, and
-- duplicate live rows at one position (keep the newest).
UPDATE document_chunk SET archived_at = NOW()
WHERE archived_at IS NULL AND fs_node_id IS NULL;

UPDATE document_chunk dc SET archived_at = NOW()
WHERE dc.archived_at IS NULL
  AND dc.id NOT IN (
      SELECT DISTINCT ON (fs_node_id, position) id
      FROM document_chunk
      WHERE archived_at IS NULL
      ORDER BY fs_node_id, position, created_at DESC, id
  );

CREATE UNIQUE INDEX document_chunk_live_position
    ON document_chunk (fs_node_id, position)
    WHERE archived_at IS NULL;

-- Every pointer starts NULL, so every document is pending and the drain
-- re-indexes the corpus once. A generation whose text is unchanged keeps its
-- rows; its vectors are recomputed together.
