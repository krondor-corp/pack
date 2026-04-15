# CRDT-Based Synced Editing

## Goal

A single user can open the same document in two browser tabs (or devices) and edits sync in real-time without conflicts. The server is the authority. Transport uses the existing SSE infrastructure for server→client and HTTP/fetch for client→server.

## Architecture

```
Browser Tab A                    Axum Server                    Browser Tab B
┌─────────────┐                ┌──────────────┐                ┌─────────────┐
│  WASM CRDT  │──PUT /sync──►  │  Rust CRDT   │  ──SSE────►   │  WASM CRDT  │
│  (yrs)      │◄────SSE──────  │  (yrs)       │  ◄──PUT────   │  (yrs)      │
│             │                │  ┌─────────┐ │                │             │
│  Editor UI  │                │  │  pg-fs   │ │                │  Editor UI  │
└─────────────┘                │  └─────────┘ │                └─────────────┘
                               └──────────────┘
```

### Components

1. **`crates/crdt/`** — Rust crate wrapping `yrs` (Yjs CRDT port)
   - Compiles to native for server use
   - Compiles to WASM via `wasm-bindgen` for browser use
   - Exposes: `Doc`, `apply_update(doc, bytes)`, `encode_state(doc)`, `encode_update(doc, state_vector)`
   - Thin wrapper — most of the heavy lifting is yrs itself

2. **Server-side (in `crates/app/`)** — document sync endpoint
   - Holds a `yrs::Doc` per active document in memory (evict on idle)
   - On client update: merge into server Doc, persist flattened markdown to pg-fs, broadcast update bytes via SSE
   - On client connect: send full state as initial SSE event

3. **Client-side WASM + JS glue** — served from `static/`
   - `crdt.wasm` + `crdt.js` (wasm-bindgen output)
   - Thin JS wrapper: listens to editor changes → encodes update → PUTs to server
   - Listens to SSE → decodes update → applies to local Doc → patches editor

## Data Flow

### Edit in Tab A

```
1. User types in Tab A
2. Editor onChange → local yrs Doc produces update bytes
3. JS sends PUT /files/sync/{path} with update bytes (binary)
4. Server receives, applies update to server-side Doc
5. Server persists Doc.getText() → pg-fs write (debounced, not every keystroke)
6. Server broadcasts update bytes on SSE channel (scoped to document path)
7. Tab B receives SSE event, applies update bytes to its local Doc
8. Tab B's editor re-renders from updated Doc state
```

### Tab opens existing document

```
1. Tab connects to SSE for document scope
2. Server sends full state vector as initial event
3. Client creates local Doc from state
4. Editor initializes with Doc content
```

## Transport Details

### Client → Server: HTTP PUT

```
PUT /files/sync/{path}
Content-Type: application/octet-stream
Body: yrs update bytes (binary)
```

Why not WebSocket: we already have SSE infra, and edits are infrequent enough that PUT per-update is fine. A single user across two tabs won't generate enough traffic to matter. If we later need multi-user collaboration, upgrade to WebSocket then.

### Server → Client: SSE

Extend existing `EventBus` with a new event variant:

```rust
pub enum AppEvent {
    DocSync(DocSyncEvent),
}

pub enum DocSyncEvent {
    /// Full state for initial load
    State { path: String, data: Vec<u8> },
    /// Incremental update from another client
    Update { path: String, data: Vec<u8> },
}
```

SSE events are scoped to `Scope::User(user_id)` — only the same user's tabs receive sync events. The SSE data is base64-encoded binary.

## Server-Side State

```rust
/// In-memory document state for active editing sessions
struct ActiveDoc {
    doc: yrs::Doc,
    last_activity: Instant,
}

/// Manages active documents
struct DocSyncManager {
    docs: DashMap<String, ActiveDoc>,  // keyed by fs path
    fs: PgFs,
}
```

- **Load**: On first sync request for a path, load content from pg-fs, create yrs Doc, populate with text
- **Merge**: Apply incoming update bytes to Doc
- **Persist**: Debounced (e.g. 2s after last edit) — extract plain text from Doc, write to pg-fs
- **Evict**: Drop in-memory Doc after idle timeout (e.g. 5 min), persist first
- **No WAL, no changelog**: pg-fs stores the final document, not a history of updates. The CRDT is only for live merge; once all tabs close, only the flat content survives.

## Crate Structure

```
crates/crdt/
├── Cargo.toml          # yrs, wasm-bindgen (optional), serde
├── src/
│   ├── lib.rs          # Core Doc wrapper, update/encode/apply
│   └── wasm.rs         # #[wasm_bindgen] exports (behind feature flag)
```

`Cargo.toml`:
```toml
[package]
name = "pack-crdt"

[lib]
crate-type = ["cdylib", "rlib"]  # cdylib for wasm, rlib for server

[features]
default = []
wasm = ["wasm-bindgen"]

[dependencies]
yrs = "0.21"
wasm-bindgen = { version = "0.2", optional = true }
```

Build WASM:
```bash
wasm-pack build crates/crdt --target web --features wasm --out-dir ../../crates/app/static/crdt
```

This drops `crdt_bg.wasm` and `crdt.js` into `static/crdt/`, served directly by Axum's static file handler.

## Editor Integration

The current Milkdown editor calls `fetch` to save on change. The sync version replaces that:

```js
import init, { Doc, encodeUpdate, applyUpdate } from "/static/crdt/crdt.js";

await init();  // load wasm

const doc = new Doc();
// Load initial state from SSE or fetch

editor.on("change", (markdown) => {
    const update = doc.applyLocalChange(markdown);
    fetch(`/files/sync/${path}`, {
        method: "PUT",
        body: update,  // binary
    });
});

// SSE listener
eventSource.addEventListener("doc_update", (e) => {
    const update = base64ToBytes(e.data);
    doc.applyRemoteUpdate(update);
    editor.setContent(doc.getText());
});
```

## What Changes vs. Current Code

| Current | With CRDT sync |
|---------|---------------|
| `PUT /files/save/{path}` with JSON `{ content }` | `PUT /files/sync/{path}` with binary update bytes |
| Server writes content directly to pg-fs | Server merges update into in-memory Doc, debounced persist to pg-fs |
| No cross-tab awareness | SSE broadcasts updates to same user's other tabs |
| `editor.js` calls fetch on debounce | `editor.js` sends CRDT updates, receives via SSE |
| No WASM | `static/crdt/` serves wasm-bindgen output |

## Phases

### Phase 1 — CRDT crate + server sync endpoint
- Create `crates/crdt/` wrapping yrs
- Add `DocSyncManager` to app state
- Add `PUT /files/sync/{path}` endpoint
- Add `DocSyncEvent` to EventBus
- Server-side only, test with curl

### Phase 2 — WASM build + client integration
- Build WASM, serve from static
- Wire editor.js to use CRDT updates instead of direct save
- SSE listener applies remote updates

### Phase 3 — Polish
- Idle eviction of in-memory docs
- Reconnect handling (client sends state vector, server diffs)
- Cursor/selection awareness (yrs supports awareness protocol)

## Open Questions

- **Markdown vs. structured**: yrs supports Text and XML types. Milkdown operates on a ProseMirror doc tree. We could sync at the markdown string level (simpler, occasional merge artifacts) or at the ProseMirror node level (yjs has a prosemirror binding, more correct). Start with markdown-level sync; upgrade if merge quality is poor.
- **Conflict with non-synced saves**: If a tab saves via the old PUT endpoint while another is using CRDT sync, the pg-fs content could diverge from the in-memory Doc. Solution: once CRDT sync exists, remove the old save endpoint.
- **Binary over SSE**: SSE is text-based. CRDT updates are binary. Base64 encoding adds ~33% overhead. Acceptable for single-user sync. If it becomes a problem, switch to WebSocket for the sync channel specifically.
