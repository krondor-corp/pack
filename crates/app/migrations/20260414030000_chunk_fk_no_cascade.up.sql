-- Let archived chunks outlive their source fs_node so the soft-archive trail
-- survives a document delete. fs_node_id becomes nullable and switches from
-- CASCADE to SET NULL; source_fs_node_id preserves the original reference.

ALTER TABLE document_chunk DROP CONSTRAINT document_chunk_fs_node_id_fkey;

ALTER TABLE document_chunk ALTER COLUMN fs_node_id DROP NOT NULL;

ALTER TABLE document_chunk ADD COLUMN source_fs_node_id UUID;
UPDATE document_chunk SET source_fs_node_id = fs_node_id WHERE source_fs_node_id IS NULL;
ALTER TABLE document_chunk ALTER COLUMN source_fs_node_id SET NOT NULL;

ALTER TABLE document_chunk
    ADD CONSTRAINT document_chunk_fs_node_id_fkey
    FOREIGN KEY (fs_node_id) REFERENCES fs_node(id) ON DELETE SET NULL;

CREATE INDEX idx_document_chunk_source_fs_node ON document_chunk (source_fs_node_id);
