//! Inline reference model for pg-fs documents.
//!
//! A **reference** is a typed, resolvable pointer embedded in document
//! markdown. References use plain markdown link syntax; what makes them a
//! reference is the href — any link whose href matches `ref:<entity>:<uuid>`.
//! Anything else is an external link.
//!
//! ```text
//! [auth design](ref:doc:7f3a1e2c-1234-5678-9abc-def012345678)
//! ```
//!
//! References store **UUIDs**, not paths or names, so renaming a document
//! doesn't break links to it. The visible `[…]` label is author intent and is
//! not kept in sync automatically. Plain markdown round-trips safely — the
//! link still looks like a link to any non-Pack tool.
//!
//! # Model
//!
//! - [`Ref`] is the parsed identity: a [`RefEntity`] plus a `Uuid`. Hashable,
//!   so consumers dedupe and key by it. `Doc`/`User`/`Widget` are first-class;
//!   anything else becomes `RefEntity::Unknown(String)` so unfamiliar refs
//!   degrade to `Missing` rather than panicking.
//! - [`ResolvedRef`] is what a resolver returns: a display string, a concrete
//!   href (e.g. `/files/…`), a [`RefStatus`] (`Ok`/`Missing`/`Unauthorized`),
//!   and an optional preview blob (hover cards, inline unfurls).
//!
//! # Resolution — [`RefRegistry`], served by `GET /refs/resolve`
//!
//! Entity data lives in different tables, so resolution is per-entity:
//! [`RefResolver`] is an async trait implemented once per kind, taking a batch
//! of `Uuid`s and returning `HashMap<Uuid, ResolvedRef>` (one SQL query per
//! batch, no type switch). [`RefRegistry`] composes resolvers behind a
//! mixed-kind batch API — group by entity, dispatch each group, merge.
//! Unregistered entities are dropped, so callers read absence as `Missing`.
//! [`DocResolver`] is the only registered impl today.
//!
//! # Search — [`RefSearchRegistry`], served by `GET /refs/search`
//!
//! The editor turns a keystroke into a ref — type `@auth`, pick a document,
//! insert `[auth design](ref:doc:…)`. That needs per-entity search, not
//! per-UUID resolve: [`RefSearch`] returns matches plus each `Uuid` so the
//! client can build the href. [`DocSearch`] matches `fs_node.path` (LIKE
//! today, trigram-upgradeable).
//!
//! # No server-side render
//!
//! Documents render client-side in the milkdown editor, so there is no
//! markdown→HTML pipeline here: refs are inserted via `/refs/search` and their
//! links resolved on click via `/refs/resolve`. A server-rendered read view
//! (public pages, no-JS export) is the one thing that would want a
//! markdown→HTML renderer — it would live here if it lands.

pub mod doc;
pub mod resolver;
pub mod search;
pub mod types;

pub use doc::{DocResolver, DocSearch};
pub use resolver::{RefRegistry, RefResolver};
pub use search::{RefSearch, RefSearchHit, RefSearchRegistry};
pub use types::{Ref, RefEntity, RefStatus, ResolvedRef};
