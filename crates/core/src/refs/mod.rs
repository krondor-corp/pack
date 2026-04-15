//! Inline reference model for pg-fs documents.
//!
//! # Overview
//!
//! A **reference** is a typed, resolvable pointer embedded in document
//! markdown. References use plain markdown link syntax; what makes them a
//! reference is the href. Any link whose href matches the pattern
//! `ref:<entity>:<uuid>` is a reference. Anything else is an external link.
//!
//! ```text
//! [auth design](ref:doc:7f3a1e2c-1234-5678-9abc-def012345678)
//! [alice](ref:user:a91b…)
//! ![](ref:widget:c42d…)        // image syntax → embedded widget render
//! ```
//!
//! References store **UUIDs**, not paths or display names. That means:
//!
//! - Renaming a document or user does not break existing references.
//! - The visible label inside `[…]` is author intent and is not kept in sync
//!   automatically — consumers may expose a "refresh label" affordance.
//! - Plain markdown files round-trip safely: the link still looks like a
//!   link to any non-Pack tool.
//!
//! # Data model
//!
//! ```text
//! ┌──────────────┐        ┌─────────────────┐
//! │ Ref          │        │ ResolvedRef     │
//! │  entity      │ ─────▶ │  display        │
//! │  id (Uuid)   │ resolve│  href           │
//! └──────────────┘        │  status         │
//!                         │  preview?       │
//!                         └─────────────────┘
//! ```
//!
//! - [`Ref`] is the parsed identity extracted from an href. It is hashable,
//!   so consumers can dedupe and key caches by it.
//! - [`RefEntity`] enumerates the entity kinds. `Doc`, `User`, `Widget` are
//!   first-class; anything else becomes `Unknown(String)` so unfamiliar refs
//!   degrade gracefully (rendered as "Missing" rather than panicking).
//! - [`ResolvedRef`] is what a resolver returns: a display string (label
//!   override or default), a concrete href (e.g. `/files/…`), a
//!   [`RefStatus`] (`Ok`, `Missing`, `Unauthorized`), and an optional
//!   preview blob (for hover cards or inline unfurls).
//!
//! # Resolution
//!
//! Entity-specific data lives in different tables, so resolution is split
//! per-entity:
//!
//! - [`RefResolver`] is an async trait implemented once per entity kind.
//!   Each implementation takes a batch of `Uuid`s and returns a
//!   `HashMap<Uuid, ResolvedRef>`. The trait is intentionally single-kind
//!   so impls can issue one SQL query per batch without a type switch.
//!
//! - [`RefRegistry`] composes multiple resolvers behind a mixed-kind batch
//!   API. Given `&[Ref]`, it groups by entity, dispatches each group to the
//!   matching resolver, and merges the results into `HashMap<Ref,
//!   ResolvedRef>`. Unknown or unregistered entities are silently dropped
//!   so callers can treat absence as `RefStatus::Missing`.
//!
//! - [`RefCache`] is a per-request coalescer: `HashMap<Ref, ResolvedRef>`.
//!   A document containing the same reference ten times hits the DB once.
//!
//! # Render pipeline (planned, not yet implemented here)
//!
//! Rendering is a two-pass walk over the markdown AST:
//!
//! 1. **Collect pass** — walk `pulldown-cmark` link events, run [`parse`]
//!    on each href, collect every [`Ref`] into a set.
//! 2. **Resolve pass** — hand the set to [`RefRegistry::resolve`], populate
//!    a [`RefCache`].
//! 3. **Rewrite pass** — walk the event stream again; for any ref link,
//!    look up the [`ResolvedRef`] in the cache and rewrite the href plus
//!    decoration (status dot, hover card class, `data-ref-status="missing"`
//!    for CSS). External links pass through untouched.
//!
//! # Searchable refs (planned)
//!
//! The editor needs to turn a user keystroke into a concrete reference —
//! "type `[[auth`, pick a doc, emit `[auth design](ref:doc:…)`". That
//! requires per-entity search, not just per-UUID resolve. See [`search`]
//! (trait sketch in this module) for the planned shape: each entity kind
//! exposes a path/name-oriented search returning `Vec<ResolvedRef>` plus
//! the originating `Uuid` so the editor can build the full href.
//!
//! Concrete entity resolvers + the render pipeline + search impls land in
//! subsequent tasks.

pub mod doc;
pub mod parse;
pub mod render;
pub mod resolver;
pub mod search;
pub mod types;

pub use doc::{DocResolver, DocSearch};
pub use parse::parse;
pub use render::{render_document, RenderOptions, RenderedDoc};
pub use resolver::{RefCache, RefRegistry, RefResolver};
pub use search::{RefSearch, RefSearchHit, RefSearchRegistry};
pub use types::{Ref, RefEntity, RefStatus, ResolvedRef};
