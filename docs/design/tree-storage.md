# Tree storage

How the folder tree is stored. Replaces "`path` is the source of truth" in
[product/pg-fs.md](../product/pg-fs.md).

**Status:** designed, not built. Roadmap step 2 in [index.md](index.md).
The shape follows the tree the author built for Quotient's memory and
assets.

## The change

Today `fs_node.path` is written by application code and everything else is
string arithmetic on it. The proposal inverts that:

| Column | Meaning |
|---|---|
| `id` | Identity. Never changes when the row moves. |
| `parent_id` | The containing folder, or null at the top level. |
| `name` | One path segment: not empty, no `/`. |
| `path` | Derived by a trigger from the parent's path and `name`. Never written by application code. |
| `archived_at` | Soft delete. |

- **Every folder is a row.** Only the root is virtual. Folders implied by
  the paths beneath them go away.
- **A move is one row update.** A trigger rewrites `path` on everything
  underneath.
- **Uniqueness is on `(user_id, parent_id, name)`** over live rows, with a
  second index for the top level because null parents compare as distinct.
  A name is free again once its row is archived.
- **`rm` archives.** Chunks and versions stay attached, and search already
  hides archived documents through the join.

## What it fixes

Each of these is a defect in the current code:

- `mv` computes a byte offset and hands it to a function that counts
  characters, so moving a folder with a non-ASCII name corrupts its
  descendants' paths.
- The hierarchy trigger builds a `LIKE` pattern from a raw path, so `_` and
  `%` in a name act as wildcards and can block unrelated writes.
- `mv` cannot see a folder that exists only implicitly.
- `rm` hard-deletes the row, and version history cascades with it.
- Trigger failures surface as raw database errors.

## Rules to carry over

- **Check first, enforce in the database.** Operations validate before
  writing and return a typed error. The trigger's own rejections carry a
  tag in the message and only fire on a race; they map to the same typed
  errors.
- **Subtree queries by prefix escape `LIKE`**, then re-check the prefix in
  code, then act by id.
- **A leaf cannot be a parent**, a folder cannot move under itself, and a
  folder with children cannot become a document. All three are trigger
  checks.
- **The cycle check needs a lock.** Two opposite moves can both pass it
  under read-committed isolation. Take a per-user advisory lock for the
  duration of `mv`.

## The backfill

The migration derives `parent_id` and `name` from existing paths:

- Create a folder row for every implied ancestor.
- Collapse `//` and trailing slashes.
- Abort, without guessing, if two live documents normalize to the same
  path.
- Count live and archived rows before and after, and fail if the totals do
  not match what the migration expected to create.

## Effect on tags

`effective_tags` is computed today by matching ancestor paths. With every
folder a row, it can walk `parent_id` instead, and "tag a folder that has
no row" stops being a special case.

## Not included

A generic installer that puts a tree on any table. Pack has one tree.
