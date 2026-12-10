//! Workspace procedures: what the browser app needs beyond the document
//! ops, to draw the file tree and a document's side views. Served over
//! `/rpc`; not in the MCP catalogue, since agents browse with `ls` and
//! `search_documents`.

pub mod backlinks;
pub mod chunks;
pub mod tree;
pub mod versions;
