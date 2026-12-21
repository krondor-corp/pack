# Agents and MCP

Pack's knowledge base is agent-facing by design: one registry of typed
**procedures** is exposed over two JSON-RPC transports, and everything that
talks to Pack programmatically — MCP agents, the `pack` CLI, the browser's
WASM islands — speaks that same surface.

## The procedure registry

A procedure is a transport-neutral `params -> result` operation
(`crates/app/src/server/procedures/`). Transports wrap it:

- **`POST /rpc`** — every procedure, raw JSON-RPC result. Consumed by the WASM
  islands (session cookie) and the CLI (API key).
- **`POST /mcp`** — an opt-in catalogue of procedures wrapped as MCP tools
  (`initialize` / `tools/list` / `tools/call`, envelope with
  `content`/`structuredContent`/`isError`), plus skills as prompts
  (`prompts/list` / `prompts/get`, see [Skills](#skills)). Consumed by Claude Desktop,
  Cursor, and other agents.

Wire shapes live in the `pack-api` crate, shared by server, CLI, and
browser — one contract, three clients. The input struct *is* the method:
each implements `Method` (`const NAME`, `type Output`), so a procedure's
name exists in exactly one place.

## The catalogue

Source of truth: `procedures::registry()` (everything) and the `McpServer`
allowlist in `state.rs` (what agents see). Today every procedure is on MCP
except `create_tag`, which is `/rpc`-only — it exists for the tag editor's
create modal; agents use registered tags.

| Procedure | What it does |
|---|---|
| `whoami` | The authenticated user (email, admin) — the auth smoke test. |
| `get_document` | Read a document (content capped at 256 KiB) + tags, effective tags, lock state. |
| `ls` | One folder's children (or the subtree with `deep`): id, path, name, kind, size. Folders first. |
| `list_documents` | Page through documents (never folders), optionally under a folder or by **effective** tags (`match: all\|any`); `total` + `next_cursor`. |
| `search_documents` | Hybrid search (BM25 + vector + path, RRF-fused per document); each hit is a document with its best passage as a snippet. |
| `search_chunks` | The same search ranking passages; each hit is one chunk with its document id, path and heading path. Both take a `tags` filter against effective tags. |
| `create_document` | Create a document with content and tags; parent folders come with it. A taken path is refused. |
| `patch_document_content` | Find a snippet (exact, unique; `jump` disambiguates) and replace it. |
| `replace_document_section` | Rewrite the body under a heading, or delete the section. |
| `insert_document_content` | Insert a block at the start, the end, or below a heading. |
| `replace_document_content` | Replace the whole content of an existing document. |
| `update_document` | `tags` **replaces** a document's or folder's own tag set; `locked` freezes/unfreezes a document — locked docs refuse edits, restores, CRDT updates, and removal. |
| `mkdir` / `mv` / `copy_document` | Create a folder; move or rename (id kept, taken path refused); copy a document's content. |
| `rm` | Archive a document/folder (chunks soft-archive). `recursive: true` for non-empty folders. Refused for locked documents. |
| `list_tags` | The tag registry: name, color, description. `include_archived`, `prefix` filters. |
| `get_tags` | A node's `tags` (own) and `effective_tags` by path. |
| `create_tag` (rpc-only) | Register a new tag (namespaced names allowed; optional hex color). |

Every procedure on an existing node takes `document`: `{"path": …}` or
`{"id": …}`. Content edits run through the document's live room, so they
merge with an open editor instead of overwriting it; the index picks the
change up from `source_version`.

Tag semantics that matter to agents: `update_document`'s `tags` replaces; folder tags are
inherited by everything inside via `effective_tags`; tags must already exist
in the registry — unknown names are rejected, there is no auto-create on
write.

## Skills

A skill is a guide in the [Agent Skills](https://agentskills.io)
format: frontmatter with a kebab-case `name` and a `description`, then the
instructions. `crates/app/src/skills/` owns them. There are two kinds:

- **Built-in** — Pack's own, in the repo's root `skills/<name>/SKILL.md`,
  compiled into the binary (add the folder and a line in `BUILTIN_FILES`).
- **User** — a document in the user's pack named `<name>.skill.md`, in any
  folder. The extension is reserved: a document with it is a skill. It is
  served once its frontmatter has a `name` and a `description`: there is
  no separate publish step, so an agent adds a skill by writing the
  document. A name is one skill: a built-in's, else the oldest
  document that claims it. `list_skills` gives each skill document with
  the `problem` that keeps it from being served, if any, and `set_skill`
  sets the two fields without touching the text. The built-in
  `write-skill` skill teaches an agent all of this. In the app the file tree gives a skill its own icon,
  its document pane shows the two fields, and the editor shows the text
  after the frontmatter.

`/mcp` serves both as **prompts** (`prompts/list`, `prompts/get`), which
clients show as slash commands (`/mcp__pack__<name>` in Claude Code). A
prompt takes no arguments and is the instructions alone, as one user
message. The list is per caller: the built-ins plus that user's own skills;
a name is one skill, so a user skill named like a built-in, or like an
older one of theirs, is left out. There is no `listChanged`
notification (the transport is POST-only), so a client sees a new skill the
next time it lists prompts, usually on reconnect.

Only the built-ins are public: they are listed on
`/.well-known/agent-skills/index.json` (see [dx/mcp](../dx/mcp.md)). A
user's skills never leave `/mcp`.

## Agents as first-class writers

Agents don't just read. `create_document`, the content edits and
`update_document` let an agent
capture a conversation as a note, tag it, and cross-reference existing docs.
Two mechanisms keep agent writes well-behaved:

- **Tag write-stamp** — an API key attached to a profile stamps every write
  with the profile's tags, so an agent's memories are always labeled with
  their project. See [tags-and-refs](tags-and-refs.md).
- **Registry-only tags** — writes may only use registered tags; there's no
  auto-create, so an agent can't fragment the tag space with typos.

## Agent hooks

MCP makes Pack available; a hook makes the agent use it without being asked.
`pack agent install claude` merges one hook into Claude Code's settings
(`~/.claude/settings.json`, or under `CLAUDE_CONFIG_DIR`; `--scope local`
for `.claude/settings.local.json`; `--settings <path>` for any other file).
Other tools' hooks in the file are left as they are, and
`pack agent uninstall claude` restores it.

The hook is a `UserPromptSubmit` command, `pack hook prompt`. On every user
message it reads the event from stdin, runs `search_chunks` on the prompt
with the CLI's saved key, and prints up to five passages inside a
`<pack-context>` block, which Claude Code adds to the model's context.

- **It fails open.** No key, server down, a slow search (3s, `--timeout-ms`)
  or an unreadable event all print nothing and exit 0. The prompt is never
  blocked.
- **It skips** slash commands and prompts under 16 characters, searches only
  the first 1,000 characters of a long prompt, and clips output to 6,000
  characters (`--max-chars`; Claude Code truncates a hook at 10,000).
- **Scope** it with `pack agent install claude --tags <tag> --limit <n>`;
  the flags are baked into the installed command.

Known limit: the lexical half of search matches on any shared word and has
no relevance floor, so an everyday prompt can pull in loosely related
passages. The block tells the model they may be unrelated; a tag scope is
the lever until retrieval has a floor. What comes next is in the
[design roadmap](../design/index.md#agent-hooks).

## Authentication

- **Browser / islands** — session cookie.
- **Agents / CLI** — `Authorization: Bearer <api key>`; keys are minted at
  `/settings/api-keys` or via the device-code flow (`pack login`).
- API surfaces (`/rpc`, `/mcp`) fail with `401` + `WWW-Authenticate`, never a
  login redirect.

## The chat (removed)

Pack previously shipped an in-app chat (threads, streaming responses, inline
tool calls). It has been **removed entirely** — UI, engine, workers, models,
and tables (the code lives in git history if a chat surface ever returns).

The design principle it proved still holds and now lives in the MCP/RPC
surface: the assistant had no private API — it called the same tools an
external agent would, which forced the tool surface to be good enough for
both.
