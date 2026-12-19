---
title: Agents (MCP + CLI)
slug: mcp
date: 2026-04-14
---

Pack exposes your corpus to external agents via the
[Model Context Protocol](https://modelcontextprotocol.io), and to your
terminal via the `pack` CLI. Same operations, same auth.

## Endpoint

`POST /mcp` — JSON-RPC 2.0, protocol `2025-06-18`. Standard methods:
`initialize`, `tools/list`, `tools/call`.

## Auth

Mint an API key at **Settings → API keys** and send it as
`Authorization: Bearer <key>`. From the CLI, `pack auth login` runs a
device-authorization flow in the browser and saves a key for you.

Keys can carry a **profile** — a tag bundle stamped onto everything the key
writes (see [Tags](/docs/tags/)).

## Tools

| Tool | What it does |
| --- | --- |
| `whoami` | The authenticated caller's identity. |
| `get_document` | Read a document, by path or id. |
| `ls` | Browse one folder. |
| `list_documents` | Page through documents under a folder or carrying tags. |
| `search_documents` | Find documents (keyword + meaning), optionally tag-filtered (`all`/`any`). |
| `search_chunks` | The same search, returning the matching passages. |
| `create_document` | Create a document. A taken path is refused. |
| `patch_document_content` | Replace a snippet of a document. |
| `replace_document_section` | Rewrite or delete the section under a heading. |
| `insert_document_content` | Add text at the start, the end, or below a heading. |
| `replace_document_content` | Replace a document's whole content. |
| `update_document` | Set tags (**replaces** the set — read with `get_tags` first to merge) or lock/unlock. |
| `mkdir` / `mv` / `copy_document` | Create a folder, move or rename, copy. |
| `rm` | Remove a document or folder. |
| `list_tags` | List tag definitions. |
| `get_tags` | A node's own + inherited tags. |

## Machine-readable setup

The app serves its own integration story: `/llms.txt` (what pack is, how to
connect, tool semantics) and `/skill.md` — a pullable skill teaching agents
to use your pack well:

```
mkdir -p ~/.claude/skills/pack
curl -fsSL https://app.pack.krondor.org/skill.md -o ~/.claude/skills/pack/SKILL.md
```

## Skills as slash commands

A skill is a short guide that teaches an agent one kind
of task. Pack hands skills to your agent as MCP prompts, which show up as
slash commands (`/mcp__pack__<name>` in Claude Code). You get Pack's
built-in skills and your own.

Your own skills are the documents in your pack named `<name>.skill.md`, in
whatever folder suits them. In the app, choose **New skill** from a folder's
menu, give the skill a name (lowercase letters, digits and hyphens) and a
description, write its instructions, and turn on **Published**. An agent can
do the same by writing a `.skill.md` document with this frontmatter:

```markdown
---
name: <name>
description: <what it does, and when to use it>
published: true
---

<the instructions>
```

A skill is served only while it is published and has both a name and a
description. Your agent picks up a new skill the next time it connects. Your skills are
private to you; only Pack's built-in ones are public, at
`/.well-known/agent-skills/index.json`.

## Client setup

All of these read the key from your environment — put
`export PACK_API_KEY=pk_…` in your shell profile once.

**Claude Code**

```
claude mcp add --transport http pack https://app.pack.krondor.org/mcp \
  --header "Authorization: Bearer $PACK_API_KEY" --scope user
```

**OpenCode** — `~/.config/opencode/opencode.json` (note `{env:…}` syntax):

```json
{ "mcp": { "pack": {
    "type": "remote",
    "url": "https://app.pack.krondor.org/mcp",
    "headers": { "Authorization": "Bearer {env:PACK_API_KEY}" }
} } }
```

**Codex** — `~/.codex/config.toml`:

```toml
[mcp_servers.pack]
url = "https://app.pack.krondor.org/mcp"
bearer_token_env_var = "PACK_API_KEY"
```

Any other MCP-over-HTTP client works the same way: point it at
`https://<your-pack>/mcp` with the bearer key — no bridge needed.

## The CLI

The CLI ships as a prebuilt `pack` binary for macOS and Linux:

```
curl -fsSL https://raw.githubusercontent.com/krondor-corp/pack/main/install.sh | sh
```

Once installed:

```
pack auth login          # device flow, saves an API key
pack auth whoami
pack doc ls /notes
pack doc get /notes/hello.md
pack doc create /notes/idea.md "…markdown…"
pack doc patch /notes/idea.md "old words" "new words"
pack tags list
pack search "async cancellation"
```

### Search on every message

```
pack agent install claude      # add the hook to Claude Code's settings
pack agent uninstall claude    # take it out again
```

With the hook installed, Claude Code searches your Pack each time you send a
message and gives the model any matching passages, so it can draw on your
notes without being told to look. Narrow what it draws on with
`--tags <tag>`. If Pack can't be reached the hook stays silent; it never
holds up a prompt.
