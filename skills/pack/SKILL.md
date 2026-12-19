---
name: pack
description: Use the pack knowledge base (MCP server "pack") well — search it before re-deriving anything previously learned, and save durable, generalizable lessons back to it. Trigger when a task touches something plausibly solved before, when the user says "write this down" / "save to pack" / "check the pack", or when a hard-won lesson emerges worth keeping across projects.
---

# Using pack

Pack ({{ host_name }}) is the user's personal knowledge base, connected as
the MCP server `pack`. It is the durable memory across projects and
sessions: search it early, write to it deliberately.

## Reading

1. **Search first.** `search_documents` finds documents by content AND
   file name; `search_chunks` returns the matching passages themselves. If a task smells like something solved before (a
   deployment pattern, a debugging scar, a setup ritual), search before
   re-deriving. An empty result is meaningful — the engine has a relevance
   floor and returns nothing rather than noise.
2. Use `tags` filters (`match: any|all`) to scope; `list_documents` for
   pure label queries; `ls`/`get_document` to browse and read whole notes.
3. The pack is self-describing: its own conventions live in notes — e.g.
   search "connecting agents to pack" for the bootstrap pattern, "coding
   philosophy" for the house worldview.

## Writing

Write a note when a lesson is **durable and generalizable** — it would
matter in a different repo, next month. Do not write session logs, TODO
lists, or anything the current repo's git history already records.

- **Style**: state the general principle first, then the concrete scar
  that proved it (real incidents, real error messages). Title = the
  principle. One note per idea; extend an existing note over creating a
  near-duplicate — search before writing.
- **Paths**: `/coding/<area>/<slug>.md` for cross-project engineering
  knowledge (`rust/`, `dx/`, `devops/`, `ui/`, `agents/`). Parent folders
  are created with the document.
- **Edits**: `create_document` never overwrites. Change an existing note
  with `patch_document_content` (a snippet), `replace_document_section`
  or `insert_document_content`; `replace_document_content` only for a
  full rewrite.
- **Cross-link** related notes with refs: `[label](ref:doc:<uuid>)` using
  the document id from search hits. Refs survive renames; paths don't.
- **Tags**: your API key's profile stamps provenance automatically. Only
  apply registry tags (`list_tags`); `update_document`'s `tags` REPLACES —
  `get_tags` and merge first. Never invent tags.
- **Respect locks**: a locked document is finalized; don't try to edit it.

## Proposing, not spamming

When you notice a save-worthy lesson mid-task, finish the task first, then
offer: "worth saving to pack?" — unless the user already asked you to
record things, in which case write it and say where you put it.
