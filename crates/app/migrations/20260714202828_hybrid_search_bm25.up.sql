-- Hybrid search: add a BM25 lexical index over chunk content (pg_search).
--
-- Requires the pg_search extension (ParadeDB) — the Postgres image must ship
-- it AND load it via shared_preload_libraries (fresh volumes get that from
-- the image's own config; reused volumes need `-c
-- shared_preload_libraries=pg_search` on the container command — bin/postgres
-- and the kamal accessory both pass it).
CREATE EXTENSION IF NOT EXISTS pg_search;

CREATE INDEX document_chunk_content_bm25 ON document_chunk
USING bm25 (id, content)
WITH (key_field = 'id');
