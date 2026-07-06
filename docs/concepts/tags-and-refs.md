# Tags and refs

Pack has exactly two ways to organize documents: **tags** and **refs**. One is
a set of labels attached to a node. The other is a directed link between
documents. Together they're the entire organizational vocabulary.

## Tags

A tag is a registered, per-user label with a color and optional description.
Tags attach to **documents and folders**, and folder tags are **inherited** by
everything inside the folder.

### The model

Fully normalized — no name strings are copied around:

- **`tag_definition`** — the registry. One row per tag: name, color,
  description, `archived_at` (tags are archived, never hard-deleted).
- **`fs_node_tag`** — junction from nodes to tag definitions, real FKs with
  `ON DELETE CASCADE`. Renaming a tag renames it everywhere instantly; there
  is no cascade job and nothing to drift.
- **`fs_node_with_tags`** — a view exposing two derived arrays per node:
  - `tags` — the node's **own** (directly-assigned) active tags. This is what
    the tag editor edits.
  - `effective_tags` — own tags ∪ every **ancestor folder's** tags. This is
    what search and filtering match.

Archived tags disappear from both arrays (and from profile/key hydration) but
keep their junction rows, so unarchiving restores them everywhere.

### Folder inheritance

Tag a folder and every document under it (recursively) carries that tag in its
`effective_tags` — searches, the tree filter, and `fs_find_by_tags` all match
descendants automatically. Documents keep their own tags on top. Inheritance
is derived live from paths, so moving a document in or out of a tagged folder
updates its effective tags with no write.

### Namespaces

A namespace is the prefix of a `namespace:value` tag name — `project:pack`
lives in the `project` namespace, plain `rust` is loose. Namespaces are
**derived, not stored**: grouping, rename (rewrites the prefix across the
namespace in one UPDATE), and archive (archives its tags) all operate on the
name prefix. `tags::parse` rejects malformed shapes (`:pack`, `project:`) at
every entry point.

Use namespaces as facets: `project:*` for what something belongs to,
`coding:*` for cross-cutting practice notes. A document can carry both, or
neither.

### Profiles and the API-key write-stamp

A **profile** is a named bundle of tags (`profile` + `profile_tag`). Attach a
profile to an API key and every write through that key (`fs_write`, `fs_edit`,
`set_tags`) is **stamped** with the profile's tags — an agent recording a
memory can't forget to label its project. Session (browser) writes are never
stamped. See `Ctx::stamp_tags`.

### The UI

One shared WASM picker everywhere (see
[FRONTEND.md](../development/FRONTEND.md)):

- **Editor / folder view** — chip editor for own tags; inherited tags shown
  muted; typing an unknown name offers "Create …" with a color swatch modal.
- **Tree filter + search** — the same picker filtering by `effective_tags`;
  only registered tags are applicable.
- **Settings → Tags** — the registry: create (namespaced names group
  automatically), recolor, archive/unarchive, rename/archive whole namespaces.

### The rule

Tags are for *retrieval narrowing*, not taxonomy. Prefer a folder tag over
tagging fifty documents individually; prefer `project:pack` + loose `rust`
over inventing `category:engineering:backend`.

## Refs

A ref is a Markdown link whose URL is `ref:doc:<uuid>`. Pack parses them on
render and resolves them to current document paths.

```md
See the [on-call runbook](ref:doc:0190cdef-1234-5678-9abc-def012345678) for
escalation policy.
```

### Why UUIDs, not paths

The first version linked by path. Every rename broke every link. Refs survive
moves because they point at identity, not location. The rendered label is
whatever the author typed (free text) — only the target is stable.

### How they're created

- **Editor** — slash-menu for "link to document", picks by title, inserts the
  `ref:doc:` link.
- **Agents** — `search_documents` returns `fs_node_id`s an agent can cite.
- **Hand-written** — allowed; the UUID is visible in the document URL.

### How they're resolved

At render time. No migration, no persistent edge table (yet — see below). The
render pipeline:

1. Parses the Markdown link.
2. Extracts the UUID from `ref:doc:<uuid>`.
3. Looks up `fs_node` by id.
4. Emits an `<a>` with the current path and the current title, plus the
   author's label.

If the target is archived, the link renders muted with a "deleted" badge.

### Backlinks

The inverse view. On any document, a **Backlinks** tab shows "what links
here" — every document with a `ref:doc:<this-id>` in its content.

The current implementation is an `ILIKE` scan of `fs_node.content`. Simple,
correct, O(n). A persistent `document_ref(src_node_id, dst_node_id UNIQUE)`
edge table is the next step — it's been specced; the UI will swap its data
source with zero template change.

## When to tag vs. when to ref

- **Tag** when you want a document to show up in a set: "this is a draft",
  "this belongs to project pack".
- **Ref** when you want to say "this document is *about* that one": citing a
  design, linking a decision, pointing at a definition.

Tags are for filtering. Refs are for reading.
