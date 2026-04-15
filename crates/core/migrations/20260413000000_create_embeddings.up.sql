CREATE EXTENSION IF NOT EXISTS vector;

-- Embedding store backing rig-postgres' PostgresVectorStore.
-- Column names/types are fixed by the rig-postgres contract:
--   id (uuid) | document (jsonb) | embedded_text (text) | embedding (vector)
-- The vector dim must match the embedding model. 1024 = Voyage voyage-3.5 default.
CREATE TABLE documents (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    document      JSONB NOT NULL,
    embedded_text TEXT NOT NULL,
    embedding     VECTOR(1024) NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_documents_embedding_cosine
    ON documents USING hnsw (embedding vector_cosine_ops);
