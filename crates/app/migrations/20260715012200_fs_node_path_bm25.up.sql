-- File names count in search: a BM25 index over fs_node.path with the
-- source_code tokenizer (splits on '/', '-', '_', '.', camelCase — the
-- default tokenizer glues "traits.md" into one token, making filename
-- tails unfindable). Feeds the hybrid query's path arm.
CREATE INDEX fs_node_path_bm25 ON fs_node
USING bm25 (id, path)
WITH (key_field = 'id', text_fields = '{"path": {"tokenizer": {"type": "source_code"}}}');
