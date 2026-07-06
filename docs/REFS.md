# Inline References

Inline references let a document link to other Pack entities (documents,
users, widgets, …) using plain markdown link syntax. They survive renames,
render with rich decoration, and degrade gracefully when their target is
missing.

This doc is the integration guide for anyone wiring the refs system into
the UI or HTTP surface. The library lives in `pack_app::fs::refs`; concrete
entity impls live alongside it.

---

## Syntax

Any markdown link whose href matches `ref:<entity>:<uuid>` is a reference.
Everything else is an external link.

```markdown
[auth design](ref:doc:7f3a1e2c-1234-5678-9abc-def012345678)
[alice](ref:user:a91b2f00-0000-0000-0000-000000000000)
![](ref:widget:c42d3e00-0000-0000-0000-000000000000)
```

- `entity` is lowercase: `doc`, `user`, `widget`. Unknown entities parse
  as `RefEntity::Unknown(..)` and render as missing.
- `uuid` is the canonical UUID of the target — stable across renames and
  moves.
- The visible label inside `[…]` is author intent. It is not automatically
  kept in sync with the target's current name; expose a "refresh label"
  action in the editor if you want syncing.

Malformed refs (bad UUID, unknown prefix, missing parts) fall through as
regular markdown links. No sanitization is performed — a broken ref
simply renders as a broken-looking link, which is the intended failure
mode.

---

## Data model

| Type | Purpose |
|---|---|
| `Ref { entity, id }` | Parsed identity extracted from an href. Hashable. |
| `RefEntity` | Enum: `Doc`, `User`, `Widget`, `Unknown(String)`. |
| `RefStatus` | `Ok`, `Missing`, `Unauthorized`. |
| `ResolvedRef { display, href, status, preview }` | What a resolver returns: label, real href (e.g. `/files/…`), status, optional preview blob. |
| `RefResolver` (trait) | Async batch resolver for one entity kind. |
| `RefRegistry` | Composes resolvers across kinds. Batch API over `&[Ref]`. |
| `RefCache` | Per-request dedupe cache. |
| `RefSearch` (trait) | Per-entity search returning `Vec<RefSearchHit>`. |
| `RefSearchRegistry` | Composes searchers, supports single-kind and fan-out queries. |
| `RefSearchHit { id, resolved, score }` | One search result; `to_ref(entity)` builds the canonical `Ref`. |

Full rustdoc: run `cargo doc -p pack-app --open` and navigate to `fs::refs`.

---

## Wiring

The registry and searcher are application state. Build them once at
startup and stash them in `AppState`.

```rust
use std::sync::Arc;
use pack_app::fs::refs::{
    DocResolver, DocSearch, RefEntity, RefRegistry, RefSearchRegistry,
};

pub struct AppState {
    pub db: Database,
    pub refs: Arc<RefRegistry>,
    pub ref_search: Arc<RefSearchRegistry>,
    // …
}

impl AppState {
    pub fn new(db: Database) -> Self {
        let mut refs = RefRegistry::new();
        refs.register(RefEntity::Doc, Box::new(DocResolver::new(db.clone())));
        // Add user/widget resolvers here as they land.

        let mut ref_search = RefSearchRegistry::new();
        ref_search.register(RefEntity::Doc, Box::new(DocSearch::new(db.clone())));

        Self {
            db,
            refs: Arc::new(refs),
            ref_search: Arc::new(ref_search),
        }
    }
}
```

---

## Rendering a document

Use `render_document` inside any handler that shows a pg-fs document.

```rust
use pack_app::fs::refs::{render_document, RenderOptions};

let rendered = render_document(
    document.content().unwrap_or(""),
    &state.refs,
    &RenderOptions::default(),
)
.await;

// rendered.html  -> String, ready to embed inside your template
// rendered.refs  -> Vec<Ref>, every reference in source order
```

### What the output looks like

Input:

```markdown
see [auth design](ref:doc:7f3a1e2c-...) for context
```

Output (resolved, default options):

```html
<p>see <span class="ref ref-doc"
           data-ref-status="ok"
           data-ref-entity="doc"
           data-ref-id="7f3a1e2c-...">
  <a href="/files/design/auth.md">auth design</a>
</span> for context</p>
```

- The `<span>` carries styling hooks and metadata — attach hover cards via
  htmx using `data-ref-entity` + `data-ref-id`.
- The `<a>` is a normal anchor pointing at the resolved location.
- For `status="missing"`, the `<a>` keeps the original `ref:…` href; style
  accordingly (strikethrough, muted color, broken-link icon).
- For `status="unauthorized"`, the resolver may supply an opaque href
  (e.g. a request-access page); treat it as such.

### Disabling decoration

For plain-text exports or email digests, pass `RenderOptions { decorate:
false }`. The span wrapper is suppressed but refs are still rewritten to
their resolved hrefs.

---

## Autocomplete endpoint

The editor needs to turn a keystroke into a ref. That requires a search
endpoint. **This endpoint is owned by the `integration` worker** — the
contract below is the agreed-upon shape.

### Recommended contract

```
GET /refs/search?kind=doc&q=<query>&limit=<n>
```

| Param | Type | Notes |
|---|---|---|
| `kind` | string | `doc`, `user`, `widget`, or comma-separated for fan-out. |
| `q` | string | Raw user query; resolver trims and escapes LIKE metachars. |
| `limit` | int | Default 10, max 50 (enforced by `DocSearch`). |

Response (JSON):

```json
{
  "hits": [
    {
      "entity": "doc",
      "id": "7f3a1e2c-...",
      "display": "auth.md",
      "href": "/files/design/auth.md",
      "status": "ok",
      "preview": "/design/auth.md",
      "score": 0.98,
      "ref": "ref:doc:7f3a1e2c-..."
    }
  ]
}
```

The `ref` field is the ready-to-embed href string — the editor drops it
straight into `[label](…)` on selection.

### Reference handler sketch (axum)

```rust
use axum::{extract::{Query, State}, Json};
use serde::{Deserialize, Serialize};
use pack_app::fs::refs::{Ref, RefEntity};

#[derive(Deserialize)]
pub struct SearchQuery {
    kind: String,
    q: String,
    #[serde(default = "default_limit")]
    limit: usize,
}
fn default_limit() -> usize { 10 }

#[derive(Serialize)]
pub struct SearchResponse { hits: Vec<SearchItem> }

#[derive(Serialize)]
pub struct SearchItem {
    entity: String,
    id: uuid::Uuid,
    display: String,
    href: String,
    status: String,
    preview: Option<String>,
    score: f32,
    r#ref: String,
}

pub async fn search(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Json<SearchResponse> {
    // Parse kind (v1: single entity; fan-out = v2)
    let entity = match q.kind.as_str() {
        "doc" => RefEntity::Doc,
        "user" => RefEntity::User,
        "widget" => RefEntity::Widget,
        other => RefEntity::Unknown(other.to_string()),
    };

    let hits = state.ref_search.search_one(&entity, &q.q, q.limit).await;

    let items = hits.into_iter().map(|h| {
        let r = h.to_ref(entity.clone());
        SearchItem {
            entity: entity.to_string(),
            id: h.id,
            display: h.resolved.display,
            href: h.resolved.href,
            status: status_str(&h.resolved.status),
            preview: h.resolved.preview,
            score: h.score,
            r#ref: r.to_href(),
        }
    }).collect();

    Json(SearchResponse { hits: items })
}
```

---

## Editor UX checklist

The editor side (HTMX + lightweight JS) should:

1. **Trigger on `[[` or `@`.** Strip the trigger from the buffered query
   and issue `hx-get /refs/search?kind=doc&q=<query>`.
2. **Render the dropdown** from the returned `hits[]`. Show `display` as
   the primary line and `preview` (full path) as a dim second line.
3. **On selection**, insert `[<display>](<ref>)` at the cursor and remove
   the trigger + query text.
4. **Keyboard nav**: up/down to choose, enter/tab to insert, escape to
   dismiss.
5. **No client-side ref validation** — let the server's next render
   express missing/unauthorized status via the `data-ref-status` attribute
   on the `<span>` wrapper.

---

## Styling hooks

Every ref wrapper carries these attributes:

```css
.ref-doc { /* color, icon */ }
.ref-user { /* avatar-style badge */ }
.ref-widget { /* inline embed */ }

.ref[data-ref-status="missing"] a {
  text-decoration: line-through;
  color: var(--muted);
  pointer-events: none;
}

.ref[data-ref-status="unauthorized"] a {
  color: var(--warning);
}
```

For htmx hover previews, use `data-ref-entity` + `data-ref-id`:

```html
<span class="ref ref-doc"
      hx-get="/refs/preview"
      hx-vals='{"entity":"doc","id":"7f3a1e2c-..."}'
      hx-trigger="mouseover delay:300ms"
      hx-target="next .ref-preview">
```

(Previews are a future endpoint — not built yet.)

---

## Failure modes

| Situation | What happens | What to show |
|---|---|---|
| Unknown href scheme (`https://…`) | Not a ref. Passes through as a plain link. | Normal link styling. |
| Malformed ref (`ref:doc:not-a-uuid`) | `parse()` returns `None`; treated as a plain link. | Plain link styling — the user sees their broken input. |
| Unknown entity (`ref:note:<uuid>`) | `RefEntity::Unknown("note")`; no resolver registered. | `data-ref-status="missing"`, original href preserved. |
| Registered entity but row missing | Resolver returns nothing. | `data-ref-status="missing"`. |
| Resolver DB error | Resolver logs and returns empty. | `data-ref-status="missing"`. Users see broken refs, you see a warning in logs. |
| Unauthorized access | Resolver emits a `ResolvedRef` with `status: Unauthorized`. | `data-ref-status="unauthorized"` + opaque href. |

The system is deliberately silent on malformed input — users will see their
typos as broken links, which is the expected signal.

---

## Adding a new entity kind

1. Define the entity string (e.g. `"initiative"`).
2. Add a variant to `RefEntity` and extend `RefEntity::parse`,
   `RefEntity::as_str`, and the tests in `parse.rs`.
3. Implement `RefResolver` for your entity — batch-fetch by UUID, build
   `ResolvedRef`s.
4. Implement `RefSearch` — your query/rank strategy.
5. Register both in `AppState::new`.

No changes to the render pipeline or the editor are required — the new
entity flows through automatically once registered.

---

## Scope and ownership

- `crates/app/src/fs/refs/**` — owned by the `resolver` coord worker.
  Library only; no HTTP.
- `crates/app/src/server/**` and `crates/app/templates/**` — owned by
  `integration`. HTTP endpoints, handler wiring, templates, JS.
- Entity models (`fs_node`, `user`, `widget`) — read-only consumers.
  Schema changes coordinate with the respective model owner.
