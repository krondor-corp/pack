# Connecting agents to pack (MCP)

How coding agents (Claude Code, Cursor, …) on this machine talk to the
production pack at `https://app.pack.krondor.org/mcp`. The setup is built
around two facts:

1. **API keys carry profiles.** A key minted with a profile stamps every
   write with that profile's tags ([product/tags-and-refs](../product/tags-and-refs.md)) —
   so "which key a project uses" decides how that project's agent-written
   notes are labeled.
2. **Worktrees.** Anything directory-scoped (Claude Code's `local` MCP
   scope, direnv) does not follow you into a fresh worktree. Repo files and
   shell environment do.

## The scheme

- **One API key per profile**, minted once at `/settings/api-keys` (attach
  the profile there) or via `pack auth login`.
- **Keys live in your shell profile** — the one place secrets sit:

  ```sh
  # ~/.zshrc (or a chmod-600 file it sources)
  export PACK_API_KEY_PACK=pk_…
  export PACK_API_KEY_MUZE=pk_…
  ```

- **Each repo commits a `.mcp.json`** naming *its own* variable — this
  repo's points at `${PACK_API_KEY_PACK}`. The file is in every checkout
  and worktree automatically; the secret never is.

`${VAR}` in `.mcp.json` expands at agent startup from the process
environment, which is per-shell, not per-directory — so every worktree
launched from your shell is already configured with the right profile.

## The global tier: agents bootstrap themselves

The per-repo file has a chicken-and-egg problem: a fresh project has no
`.mcp.json` yet. The fix is a **user-scoped fallback** registered once:

```sh
claude mcp add --transport http pack https://app.pack.krondor.org/mcp \
  --header "Authorization: Bearer pk_<default-key>" --scope user
```

Scope precedence (`local > project > user`, same-name, whole-entry) does the
rest: in repos with a committed `.mcp.json` the project entry wins with its
profile key; everywhere else the global entry answers. So in a brand-new
repo the agent already has pack — it can search the KB for this pattern,
write the repo's `.mcp.json`, and hand you the one `export` line.

Two consequences:

- **First-time setup is once per machine** (mint a default key, one
  `claude mcp add`), plus **one key-mint per new profile**. Everything else
  an agent can do for you.
- Key minting is deliberately the human step: there is no create-API-key
  procedure on `/mcp` (a key that mints keys is self-escalation). Keys come
  from `/settings/api-keys` or the device flow's browser approval.

Note the global entry bakes the key in at `add` time — `${VAR}` expansion
is a `.mcp.json`-only feature — so rotating the default key means
re-running the `claude mcp add`.

## The local dev server

Everything above is about the production pack. For the app running from
this checkout, `make dev` registers a second server, `pack-dev`, with a
seeded dev key — see [local](./local.md#the-local-mcp-server-in-claude-code).

## Adding a new project

1. Create the profile + mint a key in pack (`/settings/api-keys`).
2. Add `export PACK_API_KEY_<PROJECT>=pk_…` to your shell profile.
3. Commit a `.mcp.json` in that repo referencing the variable (copy this
   repo's and change the var name) — an agent with the global entry can do
   this step itself.

## Served integration artifacts

The app codifies its own agent story (templated with the instance's
`HOST_NAME`, public routes):

- `GET /llms.txt` — llmstxt.org-shaped: connect info, tool sharp edges,
  agent conventions.
- `GET /.well-known/agent-skills/index.json` — the Agent Skills discovery
  index: every built-in skill with the URL and sha256 digest of its
  `SKILL.md` (`/.well-known/agent-skills/<name>/SKILL.md`). Built-ins are
  the repo's root `skills/<name>/SKILL.md`, compiled into the binary, so
  `npx skills add krondor-corp/pack --skill <name>` reads the same files.
- `GET /skill.md` — the built-in `pack` skill at its first address; install
  with `curl -fsSL <host>/skill.md -o ~/.claude/skills/pack/SKILL.md`.
  Doctrine ships with the product so it can't drift from the tools.

## Gotchas

- **Trust prompt**: `.mcp.json` servers ask for one-time approval per
  workspace; worktrees may each prompt once.
- **Scope precedence** (Claude Code): `local > project (.mcp.json) > user`,
  whole-entry, no merging — a stray user- or local-scoped server named
  `pack` silently overrides/loses to this file. `claude mcp list` shows
  which one won.
- **Unset variable**: the header goes out with the literal `${…}` text (you
  get a startup warning) and the server answers 401. Check the export.
- **Auth model**: `/mcp` is bearer-key only — no OAuth flow — so clients
  must support a static header, which Claude Code and Cursor do.
