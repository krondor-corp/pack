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
| `/files/*path` | GET | show (redirects to edit for documents) |

## Chunks

| Route | Method | Handler |
|---|---|---|
| `/chunks/*path` | GET | chunk panel tab |

## Tags

| Route | Method | Handler |
|---|---|---|
| `/tags` | GET | tag registry |
| `/tags/search?q=` | GET | autocomplete |
| `/tags/for/:node_id` | GET / POST | get / set tags on a node |

## Chat

| Route | Method | Handler |
|---|---|---|
| `/chat` | GET | thread list |
| `/chat/:thread_id` | GET | single thread |
| `/chat/new` | POST | create thread |
| `/chat/:thread_id/messages` | POST | append user turn, start assistant stream |

## Search

| Route | Method | Handler |
|---|---|---|
| `/search?q=&tags=` | GET | semantic search results |

## Settings

| Route | Method | Handler |
|---|---|---|
| `/settings` | GET / POST | user settings |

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

## MCP

| Route | Method | Handler |
|---|---|---|
| `/mcp` | POST | JSON-RPC endpoint |

See [mcp-tools.md](mcp-tools.md) for the tool surface.

---

This table is hand-maintained. The source of truth is the `router()` functions under `crates/app/src/http/**/mod.rs`. If this drifts, fix it.
