# Frontend: a workspace app inside a server-rendered shell

Pack's web app has two parts. The **workspace** (`/files`: file tree,
document editor, history, chunks, backlinks) is one Yew app compiled to WASM
that talks to `/rpc`. Everything around it — the page shell, settings, admin,
tags, login — is rendered server-side (askama templates) and navigated with
htmx.

## The layers

| Layer | Tech | Lives in |
|---|---|---|
| Shell, settings, admin, tags, login | askama + htmx | `crates/app/templates/` |
| The workspace | Yew app compiled to WASM | `crates/app/wasm/src/workspace/` |
| The editor itself | Milkdown Crepe + Mermaid bundle | `crates/app/vendor/milkdown/` |
| Page-wide glue | small vanilla-JS modules (palette, key registry, toasts) | `crates/app/static/*.js` |

## The wasm crate: `crates/app/wasm` (`pack-wasm`)

One crate, split by the `islands` feature:

- **`crdt`** (always compiled) — a thin `yrs` wrapper shared by BOTH ends of
  document sync: the server links it natively (`fs/sync/`), and the
  workspace's editor uses the same functions in the browser.
- **`model`** (always compiled) — the workspace's decisions with no DOM in
  them: what a URL means (`Route`), which tree rows show, where a rename or
  a drop lands, and the save queue (`Saver`). `cargo test -p pack-wasm`
  covers it. Logic that can be stated without the DOM goes here, not in a
  component.
- **`islands` + `workspace`** (feature-gated, browser-only) — the Yew code
  and the `/rpc` client. `make wasm` builds with `--features islands` into
  ONE bundle.

## The workspace app (`/files`)

`/files` and every path under it serve one shell
(`templates/pages/files/workspace.html`), and the `workspace` module mounts
into it. The URL is the state:

```
/files/<path>?view=chunks|backlinks|history&tags=a,b&q=text
```

`<path>` is the open document, `view` its face (the editor when absent), and
`tags`/`q` the tree filter. Navigation inside the workspace is
`history.pushState`, never a page load; the ⌘K palette calls
`window.__packNavigate(url)` to do the same from outside.

| Module | Owns |
|--------|------|
| `workspace/mod.rs` | Route state, tree loading, the row menu, the header breadcrumb and save status (portals into `#header-left` / `#save-status`), shortcuts |
| `workspace/tree.rs` | Tree rows, collapse, drag-to-move, arrow-key navigation, the folder tag popover |
| `workspace/document.rs` | Title rename, lock, the edit / chunks / backlinks / history views |
| `workspace/editor.rs` | Mounting the editor bundle, live sync, autosave |
| `workspace/dialog.rs` | New document, new folder, rename, delete |
| `islands.rs` | `mount_all`, the `/rpc` client, `TagPicker` / `TagEditor` |

The exceptions to "everything over `/rpc`" are the endpoints that are not
request/response data: `/_sync/:node_id` (live document state), `/_events`
(SSE), the palette's `/palette` and the `@` picker's `/refs/search`.

### Saving

The editor never writes content directly. It keeps a `yrs` document, turns
each pause in typing (800 ms) into an update, and PUTs it to
`/_sync/:node_id` — the same room agents' edits go through, so each sees the
other. `model::Saver` allows one save in flight, sends typing that arrived
meanwhile in the next one, and keeps failed text for a retry. Remote updates
arrive on `/_events`; when one changes the text, the editor re-mounts on the
new text. Hiding or closing the tab saves at once.

## Mounting

Templates emit `<div data-island="…">` placeholders. `layouts/base.html`
loads the bundle once and calls `mount_all()` on load **and after every htmx
swap**:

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
it claims. Today the only placeholder is `data-island="workspace"`.

## Data flow: one contract, three clients

The workspace speaks the same `/rpc` procedures agents (over `/mcp`) and the
CLI use, and deserializes the same `pack-api` wire shapes (`GetDocumentOutput`,
`GetTreeOutput`, …). What only the browser needs (`get_tree`, version,
backlink and chunk listings) lives in `pack_api::workspace` and is served on
`/rpc` but left out of the MCP catalogue. `pack-api` compiles to wasm32 — if a shape change breaks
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

The bundle exports one function, `mount(el, markdown, opts)`, which returns
`{ getMarkdown, setReadOnly, focus, destroy }`. It owns everything that
touches the editor's DOM — the `@` reference picker, `ref:` link clicks, the
scroll pin — and the workspace owns loading and saving. A fenced
`mermaid` code block renders as its diagram; Mermaid and the code grammars
are split into chunks that load on first use. Rebuild and commit the output
after changing `entry.js` or a pinned version.

Rules of thumb:

- **Dev**: rust-embed reads `static/` from disk in debug builds — rebuild the
  bundle with `make wasm` and refresh; no server restart needed.
- **Release**: assets embed into the binary at compile time — run `make wasm`
  **before** `cargo build --release` (and before Docker builds).
- **CI posture**: `pack-wasm` builds natively as `pack-app`'s dependency
  (`crdt` and `model` only — the islands feature stays off). Lint the browser half
  explicitly: `cargo clippy -p pack-wasm --target wasm32-unknown-unknown
  --features islands`.

Toolchain: the `wasm32-unknown-unknown` target plus
[`wasm-pack`](https://rustwasm.github.io/wasm-pack/).

## Adding to the workspace

1. State the rule in `model.rs` with a test if it can be stated without the
   DOM.
2. Add the component under `workspace/`; read and write through `/rpc`
   procedures and `pack-api` shapes — a new capability is a new procedure,
   not a bespoke endpoint.
3. `make wasm`, then verify `cargo clippy -p pack-wasm --target
   wasm32-unknown-unknown --features islands -- -D warnings` is clean.

A widget for a server-rendered page is a separate placeholder: a
`#[function_component]`, a `[data-island='your-name']` branch in
`mount_all()`, and a `<div data-island="your-name">` in the template.

## Keybindings

One registry (`static/keys.js`, loaded first): a capture-phase listener and

```js
window.packKeys.register("mod+b", "Show or hide the file tree", fn, { inInputs: true });
```

`mod` = ⌘/ctrl; handlers are suppressed while typing unless `inInputs`;
re-registering a combo overwrites. Adding a shortcut is one `register` call — never a bespoke
`keydown` listener. `packKeys.bindings` carries descriptions, so a help
overlay can enumerate them for free. Current combos: `mod+k` palette,
`mod+s` save, `mod+b` tree visibility, `mod+shift+e` focus tree (then
arrows navigate, Enter opens, ←/→ collapse/expand, Esc back to editor).

## What belongs where

- **Anything in the workspace** (tree, editor, document views) → the Yew
  app, over `/rpc`.
- **A new page or section outside it** (settings, admin) → askama template +
  htmx.
- **A few lines of DOM glue** (copy buttons, toggles) → vanilla JS in
  `static/`.

A document path is free text under `/files/`, so nothing else may be routed
there: new endpoints go under `/rpc` or a `/_name` prefix.
