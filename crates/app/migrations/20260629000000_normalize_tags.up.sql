-- Normalize tag relationships into junction tables with real FKs to
-- tag_definition, replacing the denormalized fs_node.tags TEXT[] (which had no
-- FK and could not cascade on tag rename/delete). A view re-exposes tag names
-- to read queries so the FsNode model keeps a `tags` field.

-- fs_node <-> tag_definition
CREATE TABLE fs_node_tag (
    fs_node_id        UUID NOT NULL REFERENCES fs_node(id)        ON DELETE CASCADE,
    tag_definition_id UUID NOT NULL REFERENCES tag_definition(id) ON DELETE CASCADE,
    PRIMARY KEY (fs_node_id, tag_definition_id)
);
CREATE INDEX idx_fs_node_tag_tag ON fs_node_tag (tag_definition_id);

-- api_keys <-> tag_definition
CREATE TABLE api_key_tag (
    api_key_id        UUID NOT NULL REFERENCES api_keys(id)       ON DELETE CASCADE,
    tag_definition_id UUID NOT NULL REFERENCES tag_definition(id) ON DELETE CASCADE,
    PRIMARY KEY (api_key_id, tag_definition_id)
);
CREATE INDEX idx_api_key_tag_tag ON api_key_tag (tag_definition_id);

-- Backfill fs_node_tag from the existing TEXT[] names, resolving each name to
-- the owning user's tag_definition row. Names with no matching definition are
-- dropped (they were never valid references).
INSERT INTO fs_node_tag (fs_node_id, tag_definition_id)
SELECT fn.id, td.id
FROM fs_node fn
JOIN LATERAL unnest(fn.tags) AS tag_name ON TRUE
JOIN tag_definition td ON td.user_id = fn.user_id AND td.name = tag_name
ON CONFLICT DO NOTHING;

-- Drop the denormalized array + its GIN index.
DROP INDEX IF EXISTS idx_fs_node_tags_gin;
ALTER TABLE fs_node DROP COLUMN tags;

-- Read-side view: fs_node plus its tag names aggregated live from the junction.
-- Names join through tag_definition, so a tag rename/delete is reflected
-- automatically — no cache to keep in sync, no stale names.
-- `tags` = the node's OWN (directly-assigned) tag names — what the tag editor
-- reads/writes. `effective_tags` = own tags UNION the tags of every ancestor
-- folder, so tagging a folder is inherited by all descendants. Search and
-- find-by-tags key off `effective_tags`; the editor keys off `tags`. Both are
-- derived live, so folder retag/move reflect instantly.
-- Archived tags are invisible: they stay linked in the junction (unarchive
-- restores them) but are excluded here so reads never round-trip a name that
-- `tags::validate` (active-only) would reject on the next write.
CREATE VIEW fs_node_with_tags AS
SELECT
    fn.*,
    ARRAY(
        SELECT td.name
        FROM fs_node_tag jt
        JOIN tag_definition td ON td.id = jt.tag_definition_id
        WHERE jt.fs_node_id = fn.id
          AND td.archived_at IS NULL
        ORDER BY td.name
    ) AS tags,
    ARRAY(
        SELECT DISTINCT td.name
        FROM fs_node anc
        JOIN fs_node_tag jt ON jt.fs_node_id = anc.id
        JOIN tag_definition td ON td.id = jt.tag_definition_id
        WHERE anc.user_id = fn.user_id
          AND td.archived_at IS NULL
          AND (
              anc.id = fn.id
              OR (anc.type = 'folder' AND left(fn.path, length(anc.path) + 1) = anc.path || '/')
          )
        ORDER BY td.name
    ) AS effective_tags
FROM fs_node fn;
