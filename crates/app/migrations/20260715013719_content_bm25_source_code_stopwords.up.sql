-- Rebuild the content BM25 index: source_code tokenizer + English stopwords.
--
-- The default tokenizer let bare stopwords match ("hello there" surfaced
-- every doc containing "there") and glued identifier-ish tokens; source_code
-- splits snake_case/camelCase/dotted tokens so `node` finds `fs_node`, and
-- the stopword filter keeps disjunctive queries honest.
DROP INDEX document_chunk_content_bm25;
CREATE INDEX document_chunk_content_bm25 ON document_chunk
USING bm25 (id, content)
WITH (key_field = 'id', text_fields = '{"content": {"tokenizer": {"type": "source_code", "stopwords_language": "English"}}}');
