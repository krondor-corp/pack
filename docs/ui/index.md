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

## The wasm crate: `crates/app/wasm` (`pack-wasm`)

One crate, two halves split by the `islands` feature:

- **`crdt`** (always compiled) — a thin `yrs` wrapper shared by BOTH ends of
  document sync: the server links it natively (`fs/sync/`), and its
  `crdt::bindings::CrdtDoc` rides in the browser bundle for `editor.js`.
- **`islands`** (feature-gated, browser-only) — the Yew widgets below plus the
  `/rpc` client. `make wasm` builds with `--features islands` into ONE bundle
  serving both halves.

Current components (all in `src/lib.rs`):

- **`TagPicker`** — the shared chip + autocomplete control (browse registered
  tags on focus, narrow as you type, colored chips, optional "Create …" slot).
- **`TagEditor`** (`data-island="tag-editor"`) — the picker wired to
  `get_tags`/`update_document`: edits a document or folder's own tags; shows
  inherited (ancestor-folder) tags read-only; unknown typed names open a
  create-tag modal. Mounted in the document editor's metadata slot, and on
  demand in the tree's folder-tag popover (folders have no page of their
  own — their tags are edited on the row).

(Filtering the tree by tags is NOT an island: the ⌘K palette composes the
filter and the tree renders it server-side as an active-filter strip.)

Shared plumbing: an `rpc()` JSON-RPC client for `/rpc` (the session cookie
authenticates — same-origin fetch) and a page-lifetime `list_tags` cache.

## The contract with templates

Templates emit placeholders; the islands runtime hydrates them:

```html
<div data-island="tag-editor" data-path="{{ path }}"
     data-tags="{{ own_tags }}" data-inherited="{{ inherited_tags }}">
    {% call tag_filter::skeleton(own_tags, inherited_tags, "add a tag…") %}
</div>
```

Placeholders ship a server-rendered skeleton mirroring the mounted DOM (and
the island's initial state rides in `data-*`), so hydration never shifts
layout; `mount_all` clears the skeleton before rendering.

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

The document editor is a separate, committed bundle: Milkdown's Crepe plus
Mermaid, built from `crates/app/vendor/milkdown/` (`entry.js`, pinned in
`package.json`) into `crates/app/static/milkdown/`.

```bash
make editor  # npm ci + esbuild → crates/app/static/milkdown/
```

`editor.js` builds every editor through the bundle's `createCrepe`. A fenced
`mermaid` code block renders as its diagram; Mermaid and the code grammars
are split into chunks that load on first use. Rebuild and commit the output
after changing `entry.js` or a pinned version.

Rules of thumb:

- **Dev**: rust-embed reads `static/` from disk in debug builds — rebuild the
  bundle with `make wasm` and refresh; no server restart needed.
- **Release**: assets embed into the binary at compile time — run `make wasm`
  **before** `cargo build --release` (and before Docker builds).
- **CI posture**: `pack-wasm` builds natively as `pack-app`'s dependency (crdt
  module only — the islands feature stays off). Lint the browser half
  explicitly: `cargo clippy -p pack-wasm --target wasm32-unknown-unknown
  --features islands`.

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

## Keybindings

One registry (`static/keys.js`, loaded first): a capture-phase listener and

```js
window.packKeys.register("mod+b", "Show or hide the file tree", fn, { inInputs: true });
```

`mod` = ⌘/ctrl; handlers are suppressed while typing unless `inInputs`;
re-registering a combo overwrites, which is what makes per-swap re-init
(htmx) safe. Adding a shortcut is one `register` call — never a bespoke
`keydown` listener. `packKeys.bindings` carries descriptions, so a help
overlay can enumerate them for free. Current combos: `mod+k` palette,
`mod+s` save, `mod+b` tree visibility, `mod+shift+e` focus tree (then
arrows navigate, Enter opens, ←/→ collapse/expand, Esc back to editor).

## What belongs where

- **A new page or section** → askama template + htmx, not an island.
- **A stateful widget with server round-trips** (pickers, editors, live
  controls) → an island.
- **A few lines of DOM glue** (copy buttons, toggles) → vanilla JS in
  `static/`.

Keep islands leaf-sized. The moment an island wants to own routing or layout,
it's trying to become a SPA — stop and use a template.
