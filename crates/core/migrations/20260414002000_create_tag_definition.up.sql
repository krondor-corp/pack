CREATE TABLE tag_definition (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name        TEXT NOT NULL,
    color       TEXT NOT NULL,
    description TEXT,
    archived_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Only one active (non-archived) row per name. Archiving releases the name
-- for re-creation. Hard deletes are not permitted — never DROP tag rows.
CREATE UNIQUE INDEX idx_tag_definition_name_active
    ON tag_definition (name) WHERE archived_at IS NULL;

-- Auto-update updated_at on any UPDATE (mirrors fs_node pattern)
CREATE OR REPLACE FUNCTION tag_definition_set_updated_at()
RETURNS TRIGGER AS $$
BEGIN
    NEW.updated_at = NOW();
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER tag_definition_updated_at
    BEFORE UPDATE ON tag_definition
    FOR EACH ROW
    EXECUTE FUNCTION tag_definition_set_updated_at();
