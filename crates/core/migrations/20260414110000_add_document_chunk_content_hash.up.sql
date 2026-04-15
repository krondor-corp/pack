-- Content-hash for cheap rechunking. When a document changes, most chunks
-- are byte-identical to the previous run — we dedupe against this hash so
-- only genuinely new sections get re-embedded. Hash covers (heading_path +
-- separator + content) so changing only a heading also invalidates.

ALTER TABLE document_chunk ADD COLUMN content_hash BYTEA;

UPDATE document_chunk
SET content_hash = digest(
    COALESCE(array_to_string(heading_path, E'\n'), '') || E'\x1F' || content,
    'sha256'
);

ALTER TABLE document_chunk ALTER COLUMN content_hash SET NOT NULL;

-- Fast lookup of "is this chunk already live for this fs_node?" during rebuild.
CREATE INDEX idx_document_chunk_node_hash_live
    ON document_chunk (fs_node_id, content_hash)
    WHERE archived_at IS NULL;
