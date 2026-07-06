-- Profiles + the api-key attachment.
--
-- Namespaces are NOT a table: a namespace is purely the `namespace:value`
-- prefix of a tag's name (e.g. `project:pack` → namespace `project`). Grouping,
-- filtering and rename are derived from the prefix in SQL — no second table to
-- keep in sync. A profile is a named, reusable bundle of tags attached to an
-- API key; the key's write-stamp tags come from its profile.

-- A btree index on `name` makes prefix grouping/filtering (`name LIKE 'ns:%'`)
-- and rename cheap.
CREATE INDEX idx_tag_definition_user_name ON tag_definition (user_id, name);

-- Profiles: named, reusable tag bundles. Soft-deleted via `archived_at`.
CREATE TABLE profile (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name        TEXT NOT NULL,
    description TEXT,
    archived_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE UNIQUE INDEX idx_profile_user_name
    ON profile (user_id, name) WHERE archived_at IS NULL;

CREATE TABLE profile_tag (
    profile_id        UUID NOT NULL REFERENCES profile(id)        ON DELETE CASCADE,
    tag_definition_id UUID NOT NULL REFERENCES tag_definition(id) ON DELETE CASCADE,
    PRIMARY KEY (profile_id, tag_definition_id)
);
CREATE INDEX idx_profile_tag_tag ON profile_tag (tag_definition_id);

-- API keys attach to a profile (supersedes the direct api_key_tag junction).
ALTER TABLE api_keys
    ADD COLUMN profile_id UUID REFERENCES profile(id) ON DELETE SET NULL;

DROP TABLE api_key_tag;
