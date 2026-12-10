-- Tree storage for fs_node.
--
-- Until now a node was a path string: folders were optional ("virtual" when
-- only implied by a deeper path), a move rewrote every descendant's path in
-- application code, and rm hard-deleted rows.
--
-- From here a node is (parent_id, name). `path` stays as a column, but it is
-- derived by trigger and never written by the application. Every folder on a
-- live path is a real row. rm sets archived_at; uniqueness is over live rows.

ALTER TABLE fs_node
    ADD COLUMN parent_id UUID REFERENCES fs_node(id),
    ADD COLUMN name TEXT,
    ADD COLUMN archived_at TIMESTAMPTZ;

-- The old invariants (nothing under a document, no document over children)
-- were enforced by LIKE scans on path. They are structural now: a parent must
-- be a folder.
DROP TRIGGER fs_node_path_conflict_check ON fs_node;
DROP FUNCTION fs_node_path_conflict_check();

-- ---------------------------------------------------------------------------
-- Backfill
-- ---------------------------------------------------------------------------

-- Refuse to guess at paths the application could never have written.
DO $$
DECLARE bad INT;
BEGIN
    SELECT COUNT(*) INTO bad FROM fs_node WHERE path !~ '^(/[^/]+)+$';
    IF bad > 0 THEN
        RAISE EXCEPTION 'fs_node tree backfill: % rows have a malformed path', bad;
    END IF;
END $$;

-- Materialize every folder that existed only as a prefix of a deeper path.
-- It takes the earliest created_at and latest updated_at of what it holds,
-- which is what `ls` reported for it while it was virtual.
INSERT INTO fs_node (user_id, path, type, created_at, updated_at)
SELECT a.user_id, a.ancestor, 'folder', MIN(a.created_at), MAX(a.updated_at)
FROM (
    SELECT n.user_id, n.created_at, n.updated_at,
           array_to_string((string_to_array(n.path, '/'))[1:i], '/') AS ancestor
    FROM fs_node n
    CROSS JOIN LATERAL generate_series(
        2, array_length(string_to_array(n.path, '/'), 1) - 1
    ) AS i
) a
WHERE NOT EXISTS (
    SELECT 1 FROM fs_node e WHERE e.user_id = a.user_id AND e.path = a.ancestor
)
GROUP BY a.user_id, a.ancestor;

UPDATE fs_node SET name = regexp_replace(path, '^.*/', '');

UPDATE fs_node c
SET parent_id = p.id
FROM fs_node p
WHERE p.user_id = c.user_id
  AND p.path = regexp_replace(c.path, '/[^/]+$', '')
  AND c.path ~ '^/[^/]+/';

DO $$
DECLARE unparented INT; under_document INT;
BEGIN
    SELECT COUNT(*) INTO unparented
    FROM fs_node WHERE path ~ '^/[^/]+/' AND parent_id IS NULL;
    IF unparented > 0 THEN
        RAISE EXCEPTION 'fs_node tree backfill: % nested rows have no parent', unparented;
    END IF;

    SELECT COUNT(*) INTO under_document
    FROM fs_node c JOIN fs_node p ON p.id = c.parent_id
    WHERE p.type <> 'folder';
    IF under_document > 0 THEN
        RAISE EXCEPTION 'fs_node tree backfill: % rows sit under a document', under_document;
    END IF;
END $$;

ALTER TABLE fs_node ALTER COLUMN name SET NOT NULL;

-- ---------------------------------------------------------------------------
-- Uniqueness over live rows
-- ---------------------------------------------------------------------------

ALTER TABLE fs_node DROP CONSTRAINT fs_node_user_id_path_key;

CREATE UNIQUE INDEX fs_node_live_path ON fs_node (user_id, path)
    WHERE archived_at IS NULL;

-- NULLS NOT DISTINCT so two root-level siblings (parent_id NULL) collide too.
CREATE UNIQUE INDEX fs_node_live_sibling ON fs_node (user_id, parent_id, name)
    NULLS NOT DISTINCT
    WHERE archived_at IS NULL;

-- ---------------------------------------------------------------------------
-- Path derivation
-- ---------------------------------------------------------------------------

-- Errors carry their own SQLSTATE so the application maps them to typed
-- errors without parsing messages (fs/node.rs):
--   PF001 invalid name          PF002 parent not found
--   PF003 parent not a folder   PF004 parent is archived
--   PF005 move into own subtree
CREATE FUNCTION fs_node_derive_path() RETURNS TRIGGER AS $$
DECLARE
    parent fs_node%ROWTYPE;
BEGIN
    IF NEW.name IS NULL OR NEW.name = '' OR position('/' IN NEW.name) > 0 THEN
        RAISE EXCEPTION 'fs_node: invalid name' USING ERRCODE = 'PF001';
    END IF;

    IF NEW.parent_id IS NULL THEN
        NEW.path := '/' || NEW.name;
        RETURN NEW;
    END IF;

    SELECT * INTO parent FROM fs_node WHERE id = NEW.parent_id;
    IF NOT FOUND OR parent.user_id <> NEW.user_id THEN
        RAISE EXCEPTION 'fs_node: parent not found' USING ERRCODE = 'PF002';
    END IF;
    IF parent.type <> 'folder' THEN
        RAISE EXCEPTION 'fs_node: parent is not a folder' USING ERRCODE = 'PF003';
    END IF;
    IF NEW.archived_at IS NULL AND parent.archived_at IS NOT NULL THEN
        RAISE EXCEPTION 'fs_node: parent is archived' USING ERRCODE = 'PF004';
    END IF;
    IF TG_OP = 'UPDATE' AND NEW.parent_id IS DISTINCT FROM OLD.parent_id AND (
        parent.id = NEW.id
        OR left(parent.path, length(OLD.path) + 1) = OLD.path || '/'
    ) THEN
        RAISE EXCEPTION 'fs_node: cannot move into own subtree' USING ERRCODE = 'PF005';
    END IF;

    NEW.path := parent.path || '/' || NEW.name;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

-- Named to sort before fs_node_updated_at: that trigger's WHEN clause compares
-- OLD.path with NEW.path and must see the derived value.
CREATE TRIGGER fs_node_derive_path
    BEFORE INSERT OR UPDATE OF parent_id, name, path ON fs_node
    FOR EACH ROW
    EXECUTE FUNCTION fs_node_derive_path();

-- When a folder's path changes, re-derive its children. Each child's update
-- fires this again, so the whole subtree follows.
CREATE FUNCTION fs_node_cascade_path() RETURNS TRIGGER AS $$
BEGIN
    UPDATE fs_node SET path = NEW.path || '/' || name WHERE parent_id = NEW.id;
    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER fs_node_cascade_path
    AFTER UPDATE OF parent_id, name, path ON fs_node
    FOR EACH ROW
    WHEN (NEW.type = 'folder' AND OLD.path IS DISTINCT FROM NEW.path)
    EXECUTE FUNCTION fs_node_cascade_path();

-- ---------------------------------------------------------------------------
-- Readers see live rows only
-- ---------------------------------------------------------------------------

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
          AND anc.archived_at IS NULL
          AND td.archived_at IS NULL
          AND (
              anc.id = fn.id
              OR (anc.type = 'folder' AND left(fn.path, length(anc.path) + 1) = anc.path || '/')
          )
        ORDER BY td.name
    ) AS effective_tags
FROM fs_node fn
WHERE fn.archived_at IS NULL;

-- An archived document is not indexed.
DROP INDEX fs_node_text_backlog;
CREATE INDEX fs_node_text_backlog ON fs_node (id)
    WHERE archived_at IS NULL
      AND indexed_source_version IS DISTINCT FROM source_version;

DROP INDEX fs_node_embedding_backlog;
CREATE INDEX fs_node_embedding_backlog ON fs_node (id)
    WHERE archived_at IS NULL
      AND embedded_source_version IS DISTINCT FROM indexed_source_version;
