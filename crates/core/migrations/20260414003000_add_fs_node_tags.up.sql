-- Add user-defined tags to fs_node. Tag names are validated against
-- tag_definition at write time (see pack_core::tags::validate); the DB
-- only enforces array shape.
ALTER TABLE fs_node
    ADD COLUMN tags TEXT[] NOT NULL DEFAULT '{}';

-- GIN index for `tags && $1` (overlap) and `tags @> $1` (contains) lookups.
CREATE INDEX idx_fs_node_tags_gin ON fs_node USING GIN (tags);
