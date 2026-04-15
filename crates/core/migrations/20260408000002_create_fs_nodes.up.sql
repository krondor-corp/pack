CREATE TABLE fs_node (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    path TEXT NOT NULL UNIQUE,
    type TEXT NOT NULL CHECK (type IN ('document', 'folder')),
    content TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (
        (type = 'folder' AND content IS NULL) OR
        (type = 'document')
    )
);

-- Index for prefix-based path lookups (ls, rm, mv)
CREATE INDEX idx_fs_node_path_prefix ON fs_node (path text_pattern_ops);

-- Trigger: auto-update updated_at on any UPDATE
CREATE OR REPLACE FUNCTION fs_node_set_updated_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER fs_node_updated_at
    BEFORE UPDATE ON fs_node
    FOR EACH ROW
    EXECUTE FUNCTION fs_node_set_updated_at();

-- Trigger: enforce filesystem hierarchy invariants
-- Prevents creating a document where children already exist (would be a virtual folder)
-- Prevents creating anything under an existing document path
CREATE OR REPLACE FUNCTION fs_node_path_conflict_check()
RETURNS TRIGGER AS $$
DECLARE
    ancestor TEXT;
    segments TEXT[];
    i INT;
BEGIN
    -- Check: no existing row should be a prefix of this path (document acting as folder)
    IF EXISTS (
        SELECT 1 FROM fs_node
        WHERE NEW.path LIKE path || '/%'
        AND type = 'document'
        AND id != COALESCE(NEW.id, '00000000-0000-0000-0000-000000000000'::uuid)
    ) THEN
        RAISE EXCEPTION 'cannot create under document path'
            USING ERRCODE = 'check_violation';
    END IF;

    -- Check: if this is a document, no children should exist under its path
    IF NEW.type = 'document' THEN
        IF EXISTS (
            SELECT 1 FROM fs_node
            WHERE path LIKE NEW.path || '/%'
            AND id != COALESCE(NEW.id, '00000000-0000-0000-0000-000000000000'::uuid)
        ) THEN
            RAISE EXCEPTION 'cannot create document where children exist'
                USING ERRCODE = 'check_violation';
        END IF;
    END IF;

    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER fs_node_path_conflict_check
    BEFORE INSERT OR UPDATE ON fs_node
    FOR EACH ROW
    EXECUTE FUNCTION fs_node_path_conflict_check();
