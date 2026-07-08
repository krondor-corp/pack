-- Document locking: a locked document accepts no content mutations (write,
-- edit, CRDT updates, restore) and cannot be deleted until unlocked.
-- Timestamp flag, same posture as archived_at — never a boolean.
ALTER TABLE fs_node ADD COLUMN locked_at TIMESTAMPTZ;

-- The fs_node_with_tags view is SELECT fn.* — recreate it so the new column
-- flows through to every read path.
DROP VIEW fs_node_with_tags;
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
