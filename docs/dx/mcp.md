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

## Adding a new project

1. Create the profile + mint a key in pack (`/settings/api-keys`).
2. Add `export PACK_API_KEY_<PROJECT>=pk_…` to your shell profile.
3. Commit a `.mcp.json` in that repo referencing the variable (copy this
   repo's and change the var name).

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
