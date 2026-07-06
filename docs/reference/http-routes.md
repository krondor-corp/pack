# HTTP routes

A flat map of the router. Source: `crates/app/src/http/`.

## Status

| Route | Method | Handler |
|---|---|---|
| `/_status/liveness` | GET | liveness probe |
| `/_status/readiness` | GET | readiness probe |
| `/_status/version` | GET | build metadata |

## Auth

| Route | Method | Handler |
|---|---|---|
| `/auth/google/login` | GET | start Google OAuth |
| `/auth/google/callback` | GET | finish OAuth, set session cookie |
| `/auth/device/code` | POST | start device-code flow (CLI login) |
| `/auth/device` | GET | approval page for a pending device code |
| `/auth/device/approve` | POST | approve a device code (session required) |
| `/auth/device/token` | POST | poll for the minted API key |
| `/auth/logout` | GET | clear session |

## Files

| Route | Method | Handler |
|---|---|---|
| `/files` | GET | new-document form |
| `/files/new` | GET / POST | new form / create |
| `/files/edit/*path` | GET / POST | editor / update |
| `/files/save/*path` | PUT | autosave — writes `FsNode`, enqueues chunk+embed |
| `/files/sync/:node_id` | GET / PUT | CRDT state get / apply-update |
| `/files/versions/*path` | GET | version history tab |
| `/files/backlinks/*path` | GET | backlinks tab |
| `/files/restore/:version_id` | POST | restore as new forward version |
| `/files/delete/*path` | POST | archive document |
| `/files/mkdir` | POST | create folder |
| `/files/mv/*path` | POST | rename / relocate |
| `/files/*path` | GET | documents → editor; folders (real or virtual) → folder view (tags + tree) |

`?tags=a,b` on `/files/*path` filters the tree sidebar by effective tags and
is carried through tree navigation.

## Chunks / Refs / Palette

| Route | Method | Handler |
|---|---|---|
| `/chunks/*path` | GET | chunk panel tab |
| `/refs/…` | GET | ref resolution/search endpoints |
| `/palette` | GET | command-palette search (docs + tags JSON) |

## Tags

| Route | Method | Handler |
|---|---|---|
| `/tags/browse?tag=` | GET | browse documents by tag |

Tag reads/writes go through `/rpc` (`get_tags` / `set_tags` / `create_tag`) —
see [mcp-tools.md](mcp-tools.md).

## Search

| Route | Method | Handler |
|---|---|---|
| `/search?q=&tags=` | GET | semantic search results (tags filter = effective tags) |

## Settings

| Route | Method | Handler |
|---|---|---|
| `/settings` | GET | general settings |
| `/settings/tags` + subroutes | GET / POST | tag registry CRUD, namespace rename/archive |
| `/settings/profiles` + subroutes | GET / POST | profile CRUD (tag bundles for API keys) |
| `/settings/api-keys` + subroutes | GET / POST | mint (with profile) / revoke keys |
| `/settings/jobs` | GET | Apalis queue view |

## Admin

| Route | Method | Handler |
|---|---|---|
| `/_admin/` | GET | admin dashboard |
| `/_admin/jobs` | GET | Apalis queue inspector |
| `/_admin/chunks` | GET | chunk counts / archive management |

Admin routes require `is_admin` on the session user.

## Events

| Route | Method | Handler |
|---|---|---|
| `/_events` | GET | SSE stream, scoped by session |

## Programmatic APIs

| Route | Method | Handler |
|---|---|---|
| `/rpc` | POST | JSON-RPC over the full procedure registry (islands, CLI) |
| `/mcp` | POST | MCP server (initialize / tools/list / tools/call) |

Both return `401` + `WWW-Authenticate: Bearer` on auth failure (no login
redirect). See [mcp-tools.md](mcp-tools.md) for the procedure surface.

> Chat routes (`/chat/*`) were removed when the chat UI was sunset; the chat
> backend remains in the codebase but is not routed.

---

This table is hand-maintained. The source of truth is the `router()` functions
under `crates/app/src/http/**/mod.rs`. If this drifts, fix it.
