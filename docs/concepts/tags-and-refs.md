# Tags and refs

Pack has exactly two ways to organize documents: **tags** and **refs**. One is a flat set of labels per document. The other is a directed link between documents. Together they're the entire organizational vocabulary.

## Tags

A tag is a short slug. Each document has a set of them. There is no tag hierarchy, no tag metadata, no tag-level permissions. Every document edit also edits its tags, atomically, because tags live in an array column on `fs_node`.

### The model

- Stored as `fs_node.tags TEXT[]`, with a GIN index for membership queries.
- Normalized: lowercased, whitespace collapsed to `-`, length capped, unicode allowed.
- Distinct tag list is a view: `SELECT DISTINCT unnest(tags) FROM fs_node`.

### The UI

- **Editor chip input** — below the title on every document. Add / remove tags, autocomplete against the distinct set.
- **`/tags`** — the registry page. Shows every known tag with its document count, click to filter.
- **Filter by tag** — the file browser, search, and chat tool-calls all accept a `tags: [string]` narrowing.

### The rule

Tags are for *retrieval narrowing*, not taxonomy. "draft", "ops-runbook", "public" — fine. "category:engineering:backend" — wrong; that's what a folder or a linked index document is for.

## Refs

A ref is a Markdown link whose URL is `ref:doc:<uuid>`. Pack parses them on render and resolves them to current document paths.

```md
See the [on-call runbook](ref:doc:0190cdef-1234-5678-9abc-def012345678) for
escalation policy.
```

### Why UUIDs, not paths

The first version linked by path. Every rename broke every link. Refs survive moves because they point at identity, not location. The rendered label is whatever the author typed (free text) — only the target is stable.

### How they're created

- **Editor** — slash-menu for "link to document", picks by title, inserts the `ref:doc:` link.
- **Chat tool** — `search_documents` returns candidate refs the model can cite.
- **Hand-written** — allowed; the UUID is visible in the document URL.

### How they're resolved

At render time. No migration, no persistent edge table (yet — see below). The render pipeline:

1. Parses the Markdown link.
2. Extracts the UUID from `ref:doc:<uuid>`.
3. Looks up `fs_node` by id.
4. Emits an `<a>` with the current path and the current title, plus the author's label.

If the target is archived, the link renders muted with a "deleted" badge.

### Backlinks

The inverse view. On any document, a **Backlinks** tab shows "what links here" — every document with a `ref:doc:<this-id>` in its content.

The current implementation is an `ILIKE` scan of `fs_node.content`. Simple, correct, O(n). A persistent `document_ref(src_node_id, dst_node_id UNIQUE)` edge table is the next step — it's been specced; the UI will swap its data source with zero template change.

## When to tag vs. when to ref

- **Tag** when you want a document to show up in a set: "this is a draft", "this is a meeting note".
- **Ref** when you want to say "this document is *about* that one": citing a design, linking a decision, pointing at a definition.

Tags are for filtering. Refs are for reading.
