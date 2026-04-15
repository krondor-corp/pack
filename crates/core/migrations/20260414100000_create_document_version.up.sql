-- Per-flush document versioning. Every time DocSyncManager flushes a dirty
-- doc, it writes one row here capturing the yrs updates that accumulated
-- during that flush window, plus the denormalized flattened text for cheap
-- history-UI display and line-count diff. Restore creates a new forward row;
-- history is append-only.

CREATE TABLE document_version (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    fs_node_id    UUID NOT NULL REFERENCES fs_node(id) ON DELETE CASCADE,
    seq           BIGINT NOT NULL,
    updates       BYTEA NOT NULL,
    content_text  TEXT NOT NULL,
    author_id     UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (fs_node_id, seq)
);

CREATE INDEX idx_document_version_node_seq
    ON document_version (fs_node_id, seq DESC);
