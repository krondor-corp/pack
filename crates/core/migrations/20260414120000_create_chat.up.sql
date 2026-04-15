-- Chat app: threads, per-turn completions, messages.
-- Content blocks live in a JSONB `parts` column so the block shape (text /
-- tool_use / tool_result / future thinking / image) can grow without a
-- migration per variant.

CREATE TABLE chat_thread (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title       TEXT NOT NULL DEFAULT 'New chat',
    archived_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_chat_thread_user_live
    ON chat_thread (user_id, updated_at DESC)
    WHERE archived_at IS NULL;

CREATE TABLE chat_completion (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    thread_id           UUID NOT NULL REFERENCES chat_thread(id) ON DELETE CASCADE,
    -- Status values: 'pending' | 'running' | 'succeeded' | 'failed' | 'cancelled'.
    -- Stored as TEXT (matches FsNodeType convention) so variants are easy to add.
    status              TEXT NOT NULL DEFAULT 'pending',
    model               TEXT NOT NULL,
    prompt_snapshot     JSONB NOT NULL DEFAULT '[]'::jsonb,
    input_tokens        INT,
    output_tokens       INT,
    latency_ms          INT,
    error_kind          TEXT,
    error_message       TEXT,
    error_details       JSONB,
    cancel_requested_at TIMESTAMPTZ,
    started_at          TIMESTAMPTZ,
    finished_at         TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_chat_completion_thread
    ON chat_completion (thread_id, created_at DESC);

-- Enforce at most one non-terminal completion per thread. Matches the
-- invariant `ChatThreadManager::send_user_message` relies on.
CREATE UNIQUE INDEX idx_chat_completion_active
    ON chat_completion (thread_id)
    WHERE status IN ('pending', 'running');

CREATE TABLE chat_message (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    thread_id     UUID NOT NULL REFERENCES chat_thread(id) ON DELETE CASCADE,
    completion_id UUID REFERENCES chat_completion(id) ON DELETE SET NULL,
    -- Role values: 'user' | 'assistant' | 'tool'. Stored as TEXT per
    -- FsNodeType convention.
    role          TEXT NOT NULL,
    -- JSONB array of ContentPart: [{type: 'text', text: ...}
    --                              | {type: 'tool_use', id, name, input}
    --                              | {type: 'tool_result', tool_use_id, content, is_error}]
    parts         JSONB NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_chat_message_thread
    ON chat_message (thread_id, created_at);

-- Keep chat_thread.updated_at fresh when a message lands, so thread listings
-- can sort by "latest activity" cheaply.
CREATE OR REPLACE FUNCTION touch_chat_thread_on_message()
RETURNS trigger AS $$
BEGIN
    UPDATE chat_thread SET updated_at = NOW() WHERE id = NEW.thread_id;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_chat_message_touch_thread
AFTER INSERT ON chat_message
FOR EACH ROW EXECUTE FUNCTION touch_chat_thread_on_message();
