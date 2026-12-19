# Seeding

How a fresh branch database gets its demo content: `fixtures/seed/` holds the
corpus, `crates/app/bin/seed.rs` is the manifest + writer that loads it.

## When it runs

`bin/db.sh setup|reset|seed` (and therefore `make db-setup`, `make db-reset`,
`make db-seed`, and the `make dev` boot path) run:

```bash
DATABASE_URL=$(./bin/db.sh endpoint) cargo run --bin seed
```

The binary connects, **runs migrations first**, then seeds. It is idempotent —
safe to re-run on a database that already has the seed data (see
[Idempotency](#idempotency)).

## The two halves

### `fixtures/seed/notes/**` — the content

Real markdown documents (15 today) written as a plausible personal knowledge
base: reading logs, coffee dialling notes, Rust/Postgres write-ups, travel
notes. Prose lives here so it can be edited as markdown, not as Rust string
literals.

The directory layout under `fixtures/seed/notes/` mirrors the **pg-fs path**
each document is written to — `fixtures/seed/notes/recipes/bread/overnight-boule.md`
becomes `/recipes/bread/overnight-boule.md` in the seeded pack. (Documents that
live under the pack's `/notes/...` folder therefore sit at the doubled-looking
`fixtures/seed/notes/notes/...` on disk.)

Cross-references between documents are written as **sentinels**, because real
refs need UUIDs that don't exist until the docs are written:

```md
… see {{REF:/notes/rust/service-traits.md}} for the pattern itself.
```

### `crates/app/bin/seed.rs` — the manifest + writer

Three const tables declare everything the seed creates:

- `USERS` — seed accounts. Admins are auto-approved; the first admin owns the
  corpus.
- `TAGS` — the tag registry (name, color, description) the corpus tags must
  resolve against — pg-fs rejects unregistered tag names.
- `CORPUS` — one `DocSeed` per document: its pg-fs `path`, its `tags`, and its
  content pulled in with `include_str!("../../../fixtures/seed/notes/…")`.

The fixture files are embedded **at compile time** via `include_str!` — the
seed binary is self-contained, and a fixture edit is picked up on the next
`cargo run` (cargo tracks `include_str!` inputs, so it rebuilds automatically).

## The four passes

`seed_corpus` writes everything through the same `FsNode` ops the app uses —
no bespoke SQL — in four passes:

1. **Write** every document with sentinels intact, collecting a
   `path → node UUID` map. Parent folders materialize implicitly via pg-fs.
2. **Resolve refs** — replace each `{{REF:/path.md}}` sentinel with
   `ref:doc:<uuid>` from the map and re-write only the documents whose content
   changed. Two passes are what make circular references work: A can link B
   and B link A, since every UUID exists before any substitution happens.
3. **Tag** each document via `FsNode::set_tags` (which is why `seed_tags` must
   run first — set_tags validates against `tag_definition`).

The seed does no indexing of its own. Every write leaves its document in the
index backlog; chunks and embeddings are produced by the drain the next time
the server runs (`make dev`), and vectors need a valid `VOYAGE_API_KEY`. A
freshly-seeded database has documents and tags but no chunks until then.

## The dev API key

`bin/db.sh` passes `PACK_DEV_API_KEY` (the fixed `DEV_API_KEY` from
`bin/config`) to the seed, which gives the admin an API key with exactly that
token. It is what `make mcp-dev` hands to Claude Code, so a local agent can
call the dev app's `/mcp` without a login. The token is public on purpose:
it exists only in databases seeded through `bin/db.sh`. Run without the
variable, the seed makes no key.

The corpus also holds one user skill, `/reading-log.skill.md`, so the
dev app has a skill of the user's own to serve beside the built-ins.

## Idempotency

- **Users** — matched by email; name/admin drift is patched, admins re-approved.
- **Tags** — matched by name; existing tags are left untouched (color edits in
  `TAGS` won't overwrite a tag that already exists).
- **Dev API key** — matched by token; an existing one is left alone.
- **Documents** — `FsNode::write` upserts by path, so re-seeding rewrites
  content (bumping `document_version` history) rather than duplicating.
  A document whose content is unchanged keeps its `source_version` and is not
  re-indexed.

## Adding to the seed

1. Drop the markdown under `fixtures/seed/notes/<pg-fs path>`. Use
   `{{REF:/target/path.md}}` for links to other seeded docs.
2. Add a `DocSeed` entry to `CORPUS` with the pg-fs path, the `include_str!`,
   and its tags.
3. If it uses a new tag, register it in `TAGS` first — unregistered names make
   pass 3 fail.
4. `make db-seed` (or `db-reset` for a clean slate).
