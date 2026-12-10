# Document API

The procedure surface agents, the CLI, and the browser use, and the rule
for who writes document content. Replaces the catalogue in
[product/agents-and-mcp.md](../product/agents-and-mcp.md).

**Status:** designed, not built. Roadmap steps 3 and 4 in
[index.md](index.md). The shape follows Quotient's current memory API,
which moved away from a POSIX-style surface for the reasons below.

## Why not POSIX

The current procedures are named and shaped after shell commands (`fs_cat`,
`fs_write`, `fs_rm`). Three problems come from the shape, not the code:

- **`fs_write` is an upsert.** It replaces content behind the back of an
  open editor, whose next keystroke then overwrites the agent's write.
- **Everything is addressed by path.** A path is a name, and names change.
  Anything holding a document across a rename loses it or recreates it.
- **Half the tree operations are missing.** Agents cannot move, copy, or
  create folders; the browser does those through bespoke endpoints.

## Principles

1. **Address by path or by id.** Every procedure that acts on an existing
   document accepts either. Ids are the durable handle.
2. **Nothing that reads or changes a document creates one.** A path with
   nothing at it is `NotFound`. Only `create_document` and `mkdir` create,
   and `create_document` refuses a path that is taken.
3. **Metadata and content are separate.** `update_document` changes tags
   and lock state and never content or path.
4. **Content changes only through the live room** after a document is
   created.

## The live room is the single writer

Once a document exists, every content change, from the editor, an agent,
a restore, or an inbound sync, is applied to its room, and the room saves
to the row. There is no second path that writes `content` directly.

That removes a class of bugs: writes that an open editor overwrites,
restores that half-apply to a locked document, and an autosave endpoint
that competes with the room.

**This depends on the room being reliable, and today it is not.** A room
evicted after idling is rebuilt from text as a fresh CRDT document, so an
update from a tab that was open before the eviction may not apply. A failed
save clears the room's dirty flag, so the edit is not retried. Both have to
be fixed first; that is roadmap step 3, and how to persist room state is
not yet designed.

## Procedures

| Procedure | Does | Replaces |
|---|---|---|
| `get_document` | Read one document, by path or id | `fs_cat`, `fs_stat` |
| `list_documents` | Documents under a folder or carrying a tag, paged, no folders | `fs_find_by_tags` |
| `ls` | Browse a folder; `deep` for the subtree | `fs_ls` |
| `create_document` | Create with initial content and tags | `fs_write` |
| `update_document` | Change tags or lock state | `set_tags`, `fs_lock`, `fs_unlock` |
| `mkdir` | Create a folder and missing parents | bespoke endpoint |
| `mv` | Move or rename a document or folder | bespoke endpoint |
| `copy_document` | Copy to a new path | none |
| `rm` | Archive a document, or a folder with `recursive` | `fs_rm` |
| `patch_document_content` | Replace a unique snippet | `fs_edit` |
| `replace_document_content` | Rewrite the whole content | `fs_write` with `overwrite` |
| `insert_document_content` | Add at the start, the end, or after a heading | none |
| `replace_document_section` | Rewrite or delete the section under a heading | none |
| `search_documents` | Documents, best match first | part of today's `search_documents` |
| `search_chunks` | Passages, best match first | today's `search_documents` |
| `list_tags`, `get_tags`, `create_tag`, `whoami` | Unchanged | |

The two section procedures address content by heading path, which the
chunker already computes.

## Two search entry points

Retrieval wants the passages that answer a question. A palette or a picker
wants documents. Both run the same sources and filters and differ in the
final step:

| | `search_chunks` | `search_documents` |
|---|---|---|
| Returns | chunk, its document, heading path, text | document, with its best passage as a snippet |
| A match on the path | lifts all of that document's chunks | ranks the document directly, so one with no chunks yet is still found |
| A match on content | each chunk scores on its own | a document scores by its best chunk |
| Depth | as requested | deeper on the chunk sources, since many chunks collapse to one document |

`/refs/search`, behind the editor's `@` picker, becomes a call to
`search_documents`. That also removes its unscoped query, which today
returns other users' document paths.

## Migration

This renames every tool an existing agent configuration knows.

- `/llms.txt` and `/skill.md` are served by the app, so they change in the
  same deploy.
- The CLI's `pack fs …` commands change with it.
- Whether the old names stay as deprecated aliases for a period is open.
  There is one user today, so a clean break is cheap.
