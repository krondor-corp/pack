//! The knowledge-base subject: everything that describes the pg-fs system —
//! nodes, paths, tags, documents (chunks/versions), semantic search, refs,
//! and CRDT document sync. Each submodule owns its own queries.

pub mod document;
pub mod index;
pub mod node;
pub mod path;
pub mod refs;
pub mod search;
pub mod sync;
pub mod tags;

pub use document::Document;
pub use document::{DocumentVersion, VersionError};
pub use node::{
    DocumentSort, FsError, FsNode, FsNodeType, FsStat, ListDocumentsQuery, LsOptions,
    ResolveResult, ResolveState, RmOptions,
};
pub use path::FsPath;
