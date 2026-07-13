//! Light database wrapper types: validated newtypes that round-trip sqlx
//! (same posture as the generic template's `database/types`). Subject-owned
//! types with richer semantics (e.g. `fs::FsPath`) live with their subject.

mod email;

pub use email::{Email, EmailError};
