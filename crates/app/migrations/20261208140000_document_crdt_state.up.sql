-- The CRDT state of each document that has been opened for live editing.
--
-- A room used to be rebuilt from `fs_node.content` alone, which gives it a
-- brand-new edit history every time. An editor still holding the previous
-- history (a tab left open past the idle eviction, or across a deploy) then
-- sends updates the rebuilt room cannot place, and those edits are lost.
-- Persisting the state beside the content lets a rebuilt room pick up the
-- same history. Written in the same transaction as the content.
CREATE TABLE document_crdt_state (
    fs_node_id UUID PRIMARY KEY REFERENCES fs_node(id) ON DELETE CASCADE,
    state      BYTEA NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
