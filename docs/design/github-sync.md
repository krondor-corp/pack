# Mounts and GitHub sync

How a Pack folder is kept in step with a directory of Markdown files in a
GitHub repo, in both directions.

**Status:** designed, not built. Roadmap steps 5 to 8 in
[index.md](index.md).

## Decided

- Pack edits reach the repo as **direct commits**. Where the branch is
  protected, a specific pull-request flow takes over
  ([Protected branches](#protected-branches)).
- GitHub access is a **GitHub App**, not a personal token.
- The first mount is this repo's `web/_docs/` on `main`.
- Pack itself serves nothing publicly. "Published" means "in a mounted
  folder", and the publication is whatever builds from the repo.

## Mounts

A **mount** binds one Pack folder to one directory of one repo on one
branch:

```
/wiki/   <->   krondor-corp/pack : main : web/_docs/
```

Everything outside a mount is internal and never leaves Pack. Everything
inside one is a file in the repo.

Rules that follow from a file being the unit:

- **Markdown only.** Files ending `.md` under the directory are synced.
  Everything else in the directory is ignored, in both directions.
- **A document's name is its filename.** Inside a mount, a document's name
  must end in `.md`; creating or moving one that doesn't is refused.
- **Content equals file bytes.** Frontmatter is part of the content. Nothing
  is rewritten in transit, so "are these the same?" is a comparison of git
  blob hashes and never a diff.
- **Folders are derived.** Git has no empty directories, so an empty Pack
  folder inside a mount is not exported, and Pack folders appear as repo
  paths require them.
- **Mounts do not nest or overlap**, in Pack or in the repo.
- **Publishing is a move.** Moving a document into a mounted folder adds the
  file to the repo; moving it out deletes the file. There is no separate
  publish flag.

A mount folder can carry a tag such as `published`. Everything inside
inherits it through `effective_tags`, so agents and search can include or
exclude published material with the existing tag filter.

## State

Two tables. Names are provisional.

`mount`: owner, the folder's node id, the App installation, repo, branch,
directory, `head_sha` (the commit Pack has reconciled to), `remote_head_sha`
(the latest commit GitHub told us about), and the write mode
([direct or pull request](#protected-branches)).

`mount_file`: one row per synced file, keyed by mount and repo path. It
holds the document's node id, `synced_blob_sha` (the blob Pack and the repo
last agreed on), and `synced_source_version` (the document's
`source_version` at that moment).

`mount_file` is a table and not columns on `fs_node` because a row has to
outlive its document: a document archived in Pack still owes the repo a
delete, and a file deleted in the repo still has to be matched to the
document it archives.

Pending work is derived from this state, never enqueued:

| Pending | Condition |
|---|---|
| Inbound | `mount.remote_head_sha` differs from `mount.head_sha` |
| Outbound | a document's `source_version` differs from its `mount_file.synced_source_version`, or the document was archived or moved |

This is the same shape as the index backlogs: a write changes a version,
and a timer service notices.

## The sync service

A `runtime::Service` on a timer, one pass per mount, singleton per mount.
Each pass runs inbound first, then outbound, so outbound commits are always
built on the newest head Pack knows.

### Inbound

1. If `remote_head_sha` equals `head_sha`, there is nothing to do.
2. List the files changed between the two commits under the mount's
   directory. Past a size cap, or when the comparison is unavailable (a
   force push), walk the whole tree at the new head instead.
3. Classify each file against its `mount_file` row using the table below.
4. Set `head_sha` to the new head.

Inbound writes go through the document's live room
([document-api.md](document-api.md#the-live-room-is-the-single-writer)), so
an open editor sees the change arrive.

### Outbound

1. Collect the mount's pending documents.
2. Build **one commit** on `head_sha` containing all of them: writes,
   deletes, and renames as delete plus add.
3. Update the branch ref without force.
4. On success, advance each `mount_file` row and `head_sha`.

If the ref update is refused because the branch moved, nothing is recorded;
the next pass runs inbound first and tries again. If it is refused because
the branch is protected, the mount switches to pull-request mode.

### Per-file cases

"Pack changed" means `source_version` differs from `synced_source_version`.
"Repo changed" means the file's blob at the new head differs from
`synced_blob_sha`.

| Pack | Repo | Action |
|---|---|---|
| unchanged | unchanged | Nothing |
| changed | unchanged | Outbound: commit Pack's content |
| unchanged | changed | Inbound: write the repo's content to the document |
| changed | changed, and the two are byte-equal | Advance both pointers, write nothing |
| changed | changed, different | Conflict, below |
| archived or moved out | unchanged | Outbound: delete the file |
| unchanged | deleted | Inbound: archive the document |
| none | new file | Inbound: create the document |
| new in mount | none | Outbound: add the file |

The byte-equal row is what makes Pack's own commits harmless when they come
back through the webhook, and what makes a squash merge indistinguishable
from a plain one: comparison is by blob, never by commit.

**Renames.** In one inbound pass, a removed file and an added file with the
same blob are one rename, and the document keeps its id. Otherwise a rename
is an archive plus a create.

### Conflicts

When both sides changed a file differently:

1. The repo's content becomes the document's content. Pack's content is
   kept as a version in the document's history.
2. Pack commits its version of the file to a branch
   `pack/conflict/<name>-<short sha>` cut from the new head, and opens a
   pull request against the mount's branch.
3. Merging that pull request arrives as an ordinary inbound change. Closing
   it discards nothing: the version is still in history.

GitHub is the merge tool. Pack does not implement a three-way merge.

## Protected branches

A mount starts in **direct** mode. The first time a ref update is refused
as protected, it switches to **pull-request** mode and remembers. It
re-tests direct mode periodically, so adding the App to the branch's bypass
list switches it back.

In pull-request mode:

- **One rolling branch per mount**, `pack/sync/<mount>`, cut from the target
  branch head. Outbound commits go there.
- **One open pull request per mount.** Later edits add commits to the same
  branch.
- **Auto-merge is enabled** when the repo allows it, so required checks
  gate the change without a manual click. Required reviews still need a
  human.
- **When the target branch moves**, Pack rebuilds its branch on the new
  head. Pack force-pushes only branches under `pack/`, never the target.
- **Until the merge arrives**, the documents are "awaiting merge". They are
  not re-sent, and their content in Pack stays as edited.
- **The merge arrives inbound** and matches byte-for-byte, so pointers
  advance and nothing is written.
- **A pull request closed without merging** leaves its documents marked
  "not accepted". Pack does not reopen it. The next edit to any of them
  starts a new one, and the owner can instead discard local changes, which
  takes the repo's content.

## Links

Inside a mount, links between documents are **relative Markdown paths**,
exactly as they are in the repo. They have to be: the file must work on
GitHub and in whatever builds from it, and content must equal file bytes.

- A mounted document may not contain a `ref:doc:<uuid>` link. Exporting one
  would publish a dead link. Such a document is held back from outbound
  sync with a visible reason until the link is fixed.
- An internal document may link to a mounted one with `ref:doc:<uuid>` as
  usual. Ids are stable across renames.
- The editor's `@` picker inserts a relative path when both documents are in
  the same mount.

Relative links break on rename, as they do in any repo. Rewriting them on
`mv` is step 8 work.

**Rejected:** translating `ref:doc:` to relative paths on export and back
on import. It breaks the bytes-equal rule, a hand-written link in the repo
does not survive a round trip unchanged (`./a.md`, `a.md#section`), and
renaming one document would silently change the exported bytes of every
document that links to it.

## The GitHub App

- **Permissions:** repository contents (read and write), pull requests
  (read and write), metadata (read). Exact permission and event names to be
  confirmed against GitHub's documentation when the App is registered.
- **Events:** push, pull request, installation, installation repositories.
- **Secrets:** app id, private key, webhook secret, through `confit.toml`
  like every other secret ([dx/secrets.md](../dx/secrets.md)).
- **Tokens:** short-lived installation tokens minted per sync pass. Nothing
  long-lived is stored per mount.

**Connecting.** From settings, the owner is sent to the App's install page
with a `state` value bound to their session. The callback checks it before
recording the installation against the user. Without that check, anyone
could attach their installation to someone else's account.

**The webhook** is a public route, the only one that accepts writes without
a session or key. It:

- verifies the `X-Hub-Signature-256` HMAC over the raw body, in constant
  time, before parsing anything;
- has its own small body limit;
- ignores deliveries it has already seen (`X-GitHub-Delivery`);
- does no sync work. A push event only sets `mount.remote_head_sha`, and
  the sync service does the rest.

**Without webhooks.** The sync service also polls each mount's branch head
on a slow interval. That heals missed deliveries in production and is the
whole inbound path in local development, where GitHub cannot reach the
machine.

## Who may publish

Moving a document into a mount publishes it, and so does editing one that
is already there. An agent holding an ordinary API key should not be able
to do either by accident.

- **Creating a mount is a human step** in settings, like minting an API
  key. There is no procedure for it.
- **Writing inside a mount needs a capability on the API key**, off by
  default. Without it, a key can read mounted documents and gets a clear
  refusal on create, edit, move-in, and delete.
- **Browser sessions** can always write inside their own mounts.

Merged repo content becomes context that agents read. The repo's review
process is the gate for that; Pack applies whatever is on the branch.

## Locked documents

A locked document refuses writes. An inbound change to one is not applied:
the file is marked blocked, with the reason shown in sync status, and
applies when the document is unlocked. Outbound is unaffected, since a
locked document does not change.

## Open questions

- **Images and other assets.** A published page references images that
  live in the repo and nowhere in Pack. First version: leave them in the
  repo and let the links point at them. Whether Pack should hold binary
  files at all is a separate decision.
- **Frontmatter and tags.** Frontmatter stays opaque content for now.
  Mapping a `tags:` key to Pack tags in either direction would break
  bytes-equal unless the frontmatter is the only source.
- **Commit attribution.** Commits are authored by the App. Whether to add
  the Pack user, or the API key's profile, as a co-author.
- **Several mounts into one repo**, and one installation shared by several
  Pack users: allowed by the model, untested by the design.
- **Large first import.** A directory with thousands of files needs a page
  size and a progress display that the first version will not have.
- **Detecting protection up front.** Reading a branch's protection rules
  needs broader permissions than the App otherwise wants, which is why the
  design learns it from a refused write. Confirm that the refusal is
  distinguishable from other failures.
