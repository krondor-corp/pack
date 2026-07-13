-- Replace the generic `documents` vector table with a typed chunk table
-- tied to pg-fs nodes. Each fs_node document produces N chunks; old chunks
-- are soft-archived (archived_at) and new ones inserted on each rebuild.

DROP TABLE IF EXISTS documents;

CREATE TABLE document_chunk (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    fs_node_id    UUID NOT NULL REFERENCES fs_node(id) ON DELETE CASCADE,
    position      INT NOT NULL,
    heading_path  TEXT[] NOT NULL DEFAULT '{}',
    content       TEXT NOT NULL,
    embedding     VECTOR(1024) NOT NULL,
    archived_at   TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Fast lookup of live chunks for a given fs_node (rebuild / search filter).
CREATE INDEX idx_document_chunk_fs_node_live
    ON document_chunk (fs_node_id)
    WHERE archived_at IS NULL;

-- Cosine-distance ANN index over live chunks.
CREATE INDEX idx_document_chunk_embedding_cosine
    ON document_chunk
    USING hnsw (embedding vector_cosine_ops);
