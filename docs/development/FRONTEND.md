# Frontend: server-rendered shell + WASM islands

Pack's web app is **not** a SPA. Pages are rendered server-side (askama
templates) and navigated with htmx swaps; small interactive widgets are
**Rust/WASM islands** (Yew) mounted into placeholder divs the templates emit.
Everything else — layout, file tree, editor chrome, settings pages — is plain
HTML over the wire.

## The three layers

| Layer | Tech | Lives in |
|---|---|---|
| Pages & navigation | askama + htmx (`hx-get` → `#main-content`) | `crates/app/templates/` |
| Behavior glue | small vanilla-JS modules (editor, tree drag-drop, palette, toasts) | `crates/app/static/*.js` |
| Interactive widgets | Yew components compiled to WASM ("islands") | `crates/app/wasm/` |

## The islands crate: `crates/app/wasm` (`pack-wasm`)

One `cdylib` crate, one exported symbol: `mount_all()`.

Current components (all in `src/lib.rs`):

- **`TagPicker`** — the shared chip + autocomplete control (browse registered
  tags on focus, narrow as you type, colored chips, optional "Create …" slot).
  Both islands below render it, so the picking UX cannot drift between
  surfaces.
- **`TagEditor`** (`data-island="tag-editor"`) — edits a document or folder's
  own tags; shows inherited (ancestor-folder) tags read-only; unknown typed
  names open a create-tag modal. Mounted in the document editor's metadata
  slot and the folder view.
- **`TagFilter`** (`data-island="tag-filter"`) — filter-by-tag for the file
  tree and the search page; selections navigate to `{base}?{query}&tags=…`
  via htmx.

Shared plumbing: an `rpc()` JSON-RPC client for `/rpc` (the session cookie
authenticates — same-origin fetch), a page-lifetime `list_tags` cache shared
by all islands, and an htmx-aware `navigate()`.

## The contract with templates

Templates emit placeholders; the islands runtime hydrates them:

```html
<div data-island="tag-editor" data-path="{{ path }}"></div>
<div data-island="tag-filter" data-base="/files" data-selected="{{ filter_tags }}"></div>
```

`layouts/base.html` loads the bundle once and mounts on load **and after every
htmx swap** (swaps replace `#main-content`, destroying any mounted islands):

```html
<script type="module">
  import init, { mount_all } from "/static/wasm/pack_wasm.js";
  init().then(() => {
    mount_all();
    document.body.addEventListener("htmx:afterSettle", () => mount_all());
  });
</script>
```

`mount_all()` is idempotent — it stamps `data-island-mounted` on each element
it claims, so repeated calls only hydrate new placeholders.

## Data flow: one contract, three clients

Islands speak the same `/rpc` procedures agents (over `/mcp`) and the CLI use,
and deserialize the same `pack-api` wire shapes (`GetTagsOutput`,
`SetTagsOutput`, …). `pack-api` compiles to wasm32 — if a shape change breaks
the browser, `make wasm` breaks at compile time, not at runtime.

## Building

```bash
make wasm    # wasm-pack build crates/app/wasm --target web → crates/app/static/wasm/
```

Outputs `pack_wasm_bg.wasm` + `pack_wasm.js` (the JS glue) into
`crates/app/static/wasm/`, which is served by the same rust-embed static
handler as the rest of `static/`.

Rules of thumb:

- **Dev**: rust-embed reads `static/` from disk in debug builds — rebuild the
  bundle with `make wasm` and refresh; no server restart needed.
- **Release**: assets embed into the binary at compile time — run `make wasm`
  **before** `cargo build --release` (and before Docker builds).
- **CI posture**: `pack-wasm` is a workspace member but excluded from
  `default-members`, so native `cargo build/test/clippy` never touch it. Lint
  it explicitly: `cargo clippy -p pack-wasm --target wasm32-unknown-unknown`.

Toolchain: the `wasm32-unknown-unknown` target plus
[`wasm-pack`](https://rustwasm.github.io/wasm-pack/).

## Adding a new island

1. Write a `#[function_component]` in `crates/app/wasm/src/lib.rs` (or a new
   module) with a `Properties` struct for its `data-*` attributes.
2. Register it in `mount_all()`: query `[data-island='your-name']`, claim via
   `take_unmounted`, render with `yew::Renderer::with_root_and_props`.
3. Emit `<div data-island="your-name" data-…></div>` from a template.
4. Talk to the backend through `/rpc` procedures and `pack-api` shapes — don't
   invent bespoke endpoints.
5. `make wasm`, then verify `cargo clippy -p pack-wasm --target
   wasm32-unknown-unknown -- -D warnings` is clean.

## What belongs where

- **A new page or section** → askama template + htmx, not an island.
- **A stateful widget with server round-trips** (pickers, editors, live
  controls) → an island.
- **A few lines of DOM glue** (copy buttons, toggles) → vanilla JS in
  `static/`.

Keep islands leaf-sized. The moment an island wants to own routing or layout,
it's trying to become a SPA — stop and use a template.
