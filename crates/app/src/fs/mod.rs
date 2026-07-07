//! The knowledge-base subject: everything that describes the pg-fs system —
//! nodes, paths, tags, chunks/embeddings, versions, semantic search, refs,
//! and CRDT document sync. Each submodule owns its own queries.

pub mod chunks;
pub mod document;
pub mod node;
pub mod path;
pub mod refs;
pub mod search;
pub mod sync;
pub mod tags;
pub mod versions;

pub use document::Document;
pub use node::{
    FsError, FsNode, FsNodeType, FsStat, LsOptions, ResolveResult, ResolveState, RmOptions,
};
pub use path::FsPath;
pub use versions::{DocumentVersion, VersionError};
