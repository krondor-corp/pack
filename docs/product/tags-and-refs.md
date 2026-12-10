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
`effective_tags` — searches, the view filter, and `list_documents` all match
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
profile to an API key and every write through that key (`create_document`, the
content edits, `update_document`) is **stamped** with the profile's tags — an agent recording a
memory can't forget to label its project. Session (browser) writes are never
stamped. See `Ctx::stamp_tags`.

### The UI

- **Editor** — the WASM chip editor (see [ui](../ui/index.md)) for own
  tags; inherited tags shown muted; typing an unknown name offers "Create …"
  with a color swatch modal.
- **Folders** — no dedicated page: tag dots show on the folder's tree row,
  and the tag button (on hover) opens the same chip editor in a popover.
- **Filtering** — composed in the ⌘K palette (`#tag` tokens, mixable with
  free text) and committed as a persistent view filter on the file tree,
  matching `effective_tags`; only registered tags apply.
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

- **Editor** — the `@` picker: typing `@query` searches documents
  (`GET /refs/search`) and inserts `[display](ref:doc:<uuid>)` on selection.
- **Agents** — `search_documents` returns document ids an agent can cite.
- **Hand-written** — allowed; the UUID is visible in the document URL.

### How they're resolved

On navigation, not on render — there is no server-side render pipeline.
The editor renders the `ref:` link as-is (marked non-editable so the caret
can't land inside it); clicking one navigates to
`GET /refs/resolve/:entity/:id`, which looks up the target through the
`RefRegistry` (`crates/app/src/fs/refs/`) and redirects to its **current**
path — or 404s if the target is gone. Malformed refs just render as
broken-looking links; the user sees their typo, which is the intended
failure mode.

### Backlinks

The inverse view. On any document, a **Backlinks** tab shows "what links
here" — every document with a `ref:doc:<this-id>` in its content.

The current implementation is an `ILIKE` scan of `fs_node.content`. Simple,
correct, O(n). If it ever gets slow, a persistent edge table can replace the
scan without the UI noticing — the Backlinks tab doesn't care where its rows
come from.

## When to tag vs. when to ref

- **Tag** when you want a document to show up in a set: "this is a draft",
  "this belongs to project pack".
- **Ref** when you want to say "this document is *about* that one": citing a
  design, linking a decision, pointing at a definition.

Tags are for filtering. Refs are for reading.
