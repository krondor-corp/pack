# Chat UI — right-side expandable drawer

**Author:** cleanup worker · **Date:** 20260414 · **Status:** design, unimplemented

The user wants the chat surface to live *beside* the current page, not replace it. Pattern reference: getquotient.ai — a light icon in the top-right of the app chrome flips open a right-edge drawer that holds a searchable thread list and the active conversation. The drawer can collapse back to the icon, or expand to a fullscreen view for focused work.

This doc is the UI-layer companion to `research/chat-app.md` (mcp's backend design). It proposes component structure, state model, markup, and the minimal JS + HTMX wiring that turns mcp's `ChatThreadTemplate` context into a drawer-first experience without forking the backend for a separate "embedded" surface.

---

## 1. States

Three visible states plus the transitions between them. Persistence is per-user via `localStorage` on the browser — the server doesn't track drawer geometry.

| State | Trigger | Geometry | DOM present |
|---|---|---|---|
| **Closed** | Page load (default) or "collapse" button | Only the header icon is visible | Icon in `#chat-btn`; drawer markup is *not in the DOM* until first open |
| **Drawer** | Click `#chat-btn` | Right-anchored panel, `width: min(420px, 100vw)`, full viewport height, overlays page content with a subtle left shadow (no backdrop — user can still see/scroll the page behind) | Drawer root `<aside id="chat-drawer">` appended to `<body>` |
| **Fullscreen** | Click "expand" button inside drawer header, or visit `/chat/:id` directly | Fixed position covering viewport; drawer chrome becomes page chrome | Same drawer root; CSS class swap only — no DOM rebuild |

**Why not a modal?** A modal dims the page and steals keyboard focus. The drawer should let the user keep reading a doc while the assistant works on a side query. Scroll-lock is off in drawer state; on in fullscreen.

**Why not persist drawer-open-at-load?** A cold page load with the drawer already open would require server-rendering the thread list inline, which bloats every page on the site. Cheaper: boot closed, hydrate on first open. Add `localStorage('chat-open') === '1' && auto-open-after-load` later if the UX calls for it.

---

## 2. Component breakdown

```
#chat-btn (in app.html header)       -- opens drawer

#chat-drawer                          -- root; appended to <body> on first open
├── .chat-drawer__chrome              -- header bar inside drawer (always visible)
│   ├── .chat-drawer__search          -- inline search input (thread history)
│   ├── .chat-drawer__title           -- active thread title (only in thread view)
│   ├── .chat-drawer__expand-btn      -- fullscreen toggle
│   └── .chat-drawer__close-btn       -- collapse to icon
├── .chat-drawer__body                -- HTMX swap target
│   └── (thread list | thread messages | new-thread form)
└── .chat-drawer__composer            -- textarea + send (only in thread view)
```

**Chrome stays thin.** The user asked not for a "whole header" — just the three controls (search, expand, close) in a strip roughly 40px tall. No logo, no tabs. The search input doubles as breadcrumb: clicking the search icon opens the thread list; typing filters it.

**Body is a single HTMX swap target.** Switching between thread list and a thread is an `hx-get` that replaces `.chat-drawer__body`. No SPA routing. Back-to-list is a small icon button rendered *inside* the body by the thread template, not in the chrome — the chrome shouldn't know which view is active.

---

## 3. Markup sketch

### 3.1 Header icon (lives in `app.html`, already present — light tweak)

```html
<button id="chat-btn"
        class="app-header__btn"
        type="button"
        aria-label="Open chat"
        aria-controls="chat-drawer"
        aria-expanded="false">
    <uk-icon icon="message-square" ratio="0.75"></uk-icon>
</button>
```

Label text (`Chat`) removed — the user wants "just a light icon, not a whole header." Keep the `aria-label` for screen readers.

### 3.2 Drawer shell (new partial: `partials/chat/drawer_shell.html`)

```html
<aside id="chat-drawer"
       class="chat-drawer chat-drawer--opening"
       data-state="drawer"
       role="dialog"
       aria-label="Chat"
       aria-modal="false">
    <header class="chat-drawer__chrome">
        <form class="chat-drawer__search"
              hx-get="/chat/partials/search"
              hx-trigger="input changed delay:150ms from:find input"
              hx-target=".chat-drawer__body"
              hx-swap="innerHTML">
            <uk-icon icon="search" ratio="0.7"></uk-icon>
            <input type="search" name="q" placeholder="Search chats…" autocomplete="off">
        </form>

        <button type="button"
                class="chat-drawer__expand-btn"
                aria-label="Expand to fullscreen"
                data-chat-action="toggle-fullscreen">
            <uk-icon icon="maximize-2" ratio="0.7"></uk-icon>
        </button>

        <button type="button"
                class="chat-drawer__close-btn"
                aria-label="Close chat"
                data-chat-action="close">
            <uk-icon icon="x" ratio="0.8"></uk-icon>
        </button>
    </header>

    <div class="chat-drawer__body"
         hx-get="/chat/partials/index?chrome=drawer"
         hx-trigger="load"
         hx-swap="innerHTML">
        <div class="chat-drawer__loading">Loading…</div>
    </div>
</aside>
```

- First paint triggers an `hx-get` that fetches the thread-list partial. That endpoint is mcp's; I just call into it with `?chrome=drawer`.
- Search input is debounced 150ms; it swaps the body with search results.

### 3.3 Fullscreen toggle (CSS-only)

Fullscreen is the same `<aside>` with `data-state="fullscreen"`. One class applied to `<html>` also freezes page scroll:

```css
.chat-drawer[data-state="drawer"]     { width: min(420px, 100vw); right: 0; top: 0; bottom: 0; position: fixed; }
.chat-drawer[data-state="fullscreen"] { inset: 0; width: auto; position: fixed; }
html.chat-fullscreen                  { overflow: hidden; }
```

The expand button toggles both:

```js
drawer.dataset.state = drawer.dataset.state === 'fullscreen' ? 'drawer' : 'fullscreen';
document.documentElement.classList.toggle('chat-fullscreen', drawer.dataset.state === 'fullscreen');
expandBtn.firstElementChild.setAttribute('icon', drawer.dataset.state === 'fullscreen' ? 'minimize-2' : 'maximize-2');
```

---

## 4. State transitions & JS (one file: `static/chat.js`)

Keep it small. All state lives on `#chat-drawer[data-state]` + `localStorage('chat-ui-state')`. The drawer element is appended to `<body>` the first time the user clicks the icon — subsequent opens just un-hide it.

```js
(function() {
    const STORAGE_KEY = 'chat-ui-state';      // '' | 'drawer' | 'fullscreen'
    const DRAWER_PARTIAL_URL = '/chat/partials/drawer_shell';

    let drawer = null;

    async function ensureDrawer() {
        if (drawer) return drawer;
        const res = await fetch(DRAWER_PARTIAL_URL, { headers: { 'HX-Request': 'true' } });
        const html = await res.text();
        document.body.insertAdjacentHTML('beforeend', html);
        drawer = document.getElementById('chat-drawer');
        htmx.process(drawer);                  // hook up hx-* on freshly-injected nodes
        bindDrawerControls(drawer);
        return drawer;
    }

    function bindDrawerControls(d) {
        d.addEventListener('click', (e) => {
            const action = e.target.closest('[data-chat-action]')?.dataset.chatAction;
            if (!action) return;
            if (action === 'close') setState('');
            if (action === 'toggle-fullscreen')
                setState(d.dataset.state === 'fullscreen' ? 'drawer' : 'fullscreen');
        });
        // ESC closes from fullscreen to drawer; from drawer to closed
        document.addEventListener('keydown', (e) => {
            if (e.key !== 'Escape' || !drawer) return;
            if (d.dataset.state === 'fullscreen') setState('drawer');
            else if (d.dataset.state === 'drawer') setState('');
        });
    }

    function setState(s) {
        localStorage.setItem(STORAGE_KEY, s);
        if (!drawer) return;
        drawer.dataset.state = s || '';
        drawer.hidden = s === '';
        document.documentElement.classList.toggle('chat-fullscreen', s === 'fullscreen');
        document.getElementById('chat-btn')?.setAttribute('aria-expanded', s !== '');
    }

    document.addEventListener('DOMContentLoaded', () => {
        document.getElementById('chat-btn')?.addEventListener('click', async () => {
            await ensureDrawer();
            setState(drawer.dataset.state === '' ? 'drawer' : '');
        });
    });
})();
```

Lines of code: ~40. No framework. The drawer partial URL is the only coupling to mcp's backend — it renders `drawer_shell.html`, which hx-loads the thread list.

**Why not Alpine / HTMX-ext-alpine?** The project uses vanilla JS for sidebar + nav toggles (see `app.html` inline script). Consistency wins.

---

## 5. Backend endpoints cleanup needs mcp to add

Templates live in my scope; handlers in mcp's. To render the drawer I need these three handlers to exist (or be slight variants of what Phase 0 already ships):

| Method + path | Returns | Used by |
|---|---|---|
| `GET /chat/partials/drawer_shell` | `partials/chat/drawer_shell.html` (no data — pure chrome) | `static/chat.js` on first open |
| `GET /chat/partials/index?chrome=drawer` | Thread list partial, same data as full page but lighter wrapper | First `hx-get` inside drawer body |
| `GET /chat/partials/search?q=…` | Matching threads, truncated to last ~30 | Debounced search input |
| `GET /chat/:id?chrome=drawer` | Existing thread page wrapped in drawer chrome | Click a thread row |

The `chrome` query param is the cleanest way to share one handler between the fullscreen `/chat/:id` page and the drawer view — the handler renders the same `ChatThreadTemplate` struct with a different outer wrapper selection:

```rust
match chrome {
    Chrome::Page       => render!("pages/chat/thread.html", ctx),
    Chrome::Drawer     => render!("partials/chat/thread_drawer.html", ctx),
    Chrome::Fullscreen => render!("pages/chat/thread.html", ctx),  // same as page
}
```

From cleanup's side, both `pages/chat/thread.html` and `partials/chat/thread_drawer.html` bind the *same field names* on the context struct — the only difference is HTML scaffolding. That means no divergent template contracts.

---

## 6. Search UX

Two modes, no page switch:

1. **Empty query** — drawer body shows "Recent" thread list (most-recent-first, paginated at 30).
2. **Non-empty query** — drawer body shows filtered list. Filter criteria (mcp to confirm):
   - thread title substring (cheap, indexed via `ILIKE`);
   - message content substring across the thread's user + assistant messages (requires a `chat_message.parts -> text` scan — consider a trigram index later; for Phase 0 a `WHERE parts::text ILIKE $1` is fine at our scale);
   - fallback to `.parts::text` regex for short-term; revisit when we have enough history to need proper full-text.

The search input is *always* the top-most chrome element in the drawer — the user specifically liked that "light search" affordance. Active thread view shows the title *below* the search strip, so search stays one keystroke away.

---

## 7. Edge cases & decisions

- **Drawer open on a non-chat page.** The header icon is global (in `app.html`), so the drawer must not leak state from the current page. Solution: the drawer is its own document subtree; no inherited scroll/focus traps.
- **Thread live on fullscreen, user shrinks to drawer.** Same DOM; CSS only. No refetch.
- **User on `/chat/:id` fullscreen page reloads.** Server renders fullscreen directly; JS still runs and notices `data-state="fullscreen"` was set by the server, so it reconciles `localStorage` on boot. If the user then clicks "collapse to drawer," we navigate back to the prior page via `history.back()` *if* there is history, otherwise to `/files`.
- **Mobile (<600px).** Drawer becomes 100vw; identical to fullscreen. Hide the expand button in this viewport (no-op).
- **SSE connection.** Mcp's design streams via `/_events` scoped to `Scope::User`. That connection lives on the *page*, not the drawer — so if the drawer is the only thing open on an unrelated page (e.g. `/files`), we still need the SSE subscription. Option A: `app.html` always opens the user SSE channel. Option B: the drawer mounts its own SSE. A is simpler and lets other features (notifications) piggy-back. Recommend A; flag for mcp.
- **Two tabs both open the drawer.** Both share `localStorage('chat-ui-state')` — on tab switch there might be a flash as the state reconciles. Acceptable; skip cross-tab sync unless reported as annoying.
- **Accessibility.** `role="dialog"` + `aria-modal="false"` (we don't trap focus, page is still usable). Tab order: search → expand → close → body. Escape collapses one level (fullscreen → drawer → closed). Focus returns to `#chat-btn` on close.

---

## 8. Out of scope for this drawer

- Notification badges on the icon (unread assistant turns). Add when we can count them.
- Draggable resize handle on the drawer's left edge. Nice-to-have; user didn't ask.
- Multi-thread tabs inside the drawer. The icon + search is enough; switching is one click.
- Voice input / attachments. Wait for mcp to surface them in `ContentPart`.
- Animated slide-in. A 150ms `transform: translateX` on open/close is cheap; include it but keep the property list small so reduced-motion users get the instant variant.

---

## 9. Build order (once mcp's Phase 0 handlers land)

1. **Chrome contract** — write `partials/chat/drawer_shell.html` + `static/chat.js` + `static/css/chat.css`. Hardcode the body `hx-get` to mcp's partial URL even before it exists; mcp gets an inbox ask.
2. **Thread list partial** — `partials/chat/thread_list.html` binding mcp's thread-row fields. Works for both drawer and page index.
3. **Thread view partial + page** — `pages/chat/thread.html` (fullscreen chrome) + `partials/chat/thread_drawer.html` (drawer chrome) sharing the message list + composer via an `{% include %}`.
4. **Message + tool-use partials** — `partials/chat/message.html`, `partials/chat/tool_call.html`, `partials/chat/completion_status.html` — these are the HTMX-swap targets for mcp's SSE events.
5. **Search partial** — `partials/chat/search_results.html` (same fields as thread list).

Stage 1 can be built *today* with a stubbed mcp endpoint; stages 2–5 land as mcp's Phase 0 stabilises.

---

## 10. Open questions for mcp

1. Is `?chrome=drawer` acceptable, or prefer `Accept: application/vnd.pack.drawer+html` / a custom `HX-Chrome` header? (Recommend query param.)
2. Template struct field names (see inbox message 20260414T034338Z).
3. Who owns the SSE mount point in `app.html`? I think you (events are yours); I just consume via hx-swap on named targets.
4. Do you want me to render the search endpoint's HTML, or should you return JSON and I render it client-side? Strongly prefer you return HTML — matches the rest of the site.
