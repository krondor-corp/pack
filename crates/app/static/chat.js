/* Chat drawer controller.
   States: '' (closed) | 'drawer' | 'fullscreen'. Persisted in localStorage.
   Thread ID also persisted — URL ?chat=<id> wins over localStorage on load. */

(function () {
    const STORAGE_STATE = 'chat-ui-state';
    const STORAGE_THREAD = 'chat-thread-id';
    const STORAGE_WIDTH = 'chat-drawer-width';
    const URL_PARAM = 'chat';
    const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    const MIN_W = 280;
    const MAX_W = 600;

    /* Apply any persisted drawer width before the drawer exists — avoids a
       flash at default 420px. Integration's CSS also reads --chat-drawer-w. */
    (function applyPersistedWidth() {
        const raw = parseInt(localStorage.getItem(STORAGE_WIDTH), 10);
        if (!Number.isFinite(raw)) return;
        const w = Math.max(MIN_W, Math.min(MAX_W, raw));
        document.documentElement.style.setProperty('--chat-drawer-w', w + 'px');
    })();

    function DRAWER_HTML(initialUrl) {
        return `
<aside id="chat-drawer"
       class="chat-drawer chat-drawer--opening"
       data-state="drawer"
       role="dialog"
       aria-label="Chat"
       aria-modal="false">
    <div class="chat-drawer__resize"
         role="separator"
         aria-orientation="vertical"
         aria-label="Resize chat"
         data-chat-action="resize-start"></div>
    <form method="post"
          action="/chat"
          hx-post="/chat"
          hx-target=".chat-drawer__body"
          hx-swap="innerHTML"
          class="chat-drawer__ghost-form chat-drawer__ghost-form--new">
        <button type="submit"
                class="chat-drawer__ghost-btn chat-drawer__ghost-btn--new"
                aria-label="New thread"
                title="New thread">
            <uk-icon icon="plus" ratio="0.95"></uk-icon>
        </button>
    </form>
    <details class="chat-drawer__ghost-details chat-drawer__ghost-details--recent"
             hx-get="/chat/recent"
             hx-trigger="toggle once"
             hx-target="find .chat-recent__panel"
             hx-swap="innerHTML">
        <summary class="chat-drawer__ghost-btn chat-drawer__ghost-btn--recent"
                 aria-label="Recent chats"
                 title="Recent chats">
            <uk-icon icon="history" ratio="0.95"></uk-icon>
        </summary>
        <nav class="chat-recent__panel">
            <div class="chat-drawer__loading">Loading…</div>
        </nav>
    </details>
    <div class="chat-drawer__title" aria-live="polite"></div>
    <button type="button"
            class="chat-drawer__ghost-btn chat-drawer__ghost-btn--expand"
            aria-label="Toggle fullscreen"
            data-chat-action="toggle-fullscreen">
        <uk-icon class="chat-drawer__icon-expand" icon="maximize-2" ratio="0.95"></uk-icon>
        <uk-icon class="chat-drawer__icon-shrink" icon="minimize-2" ratio="0.95"></uk-icon>
    </button>
    <button type="button"
            class="chat-drawer__ghost-btn chat-drawer__ghost-btn--close"
            aria-label="Close chat"
            data-chat-action="close">
        <uk-icon icon="x" ratio="0.95"></uk-icon>
    </button>
    <div class="chat-drawer__body chat-swap-region"
         hx-get="${initialUrl}"
         hx-trigger="load"
         hx-swap="innerHTML">
        <div class="chat-drawer__loading">Loading…</div>
    </div>
</aside>`;
    }

    let drawer = null;
    let currentThreadId = null;

    function validId(id) { return typeof id === 'string' && UUID_RE.test(id); }

    function urlThreadId() {
        const p = new URLSearchParams(location.search).get(URL_PARAM);
        return validId(p) ? p : null;
    }

    function storedThreadId() {
        const v = localStorage.getItem(STORAGE_THREAD);
        return validId(v) ? v : null;
    }

    function setUrlThread(id) {
        const u = new URL(location.href);
        if (id) u.searchParams.set(URL_PARAM, id);
        else u.searchParams.delete(URL_PARAM);
        if (u.href !== location.href) history.replaceState(history.state, '', u);
    }

    function setThread(id) {
        currentThreadId = validId(id) ? id : null;
        if (currentThreadId) {
            localStorage.setItem(STORAGE_THREAD, currentThreadId);
            setUrlThread(currentThreadId);
        } else {
            localStorage.removeItem(STORAGE_THREAD);
            setUrlThread(null);
        }
    }

    function initialDrawerUrl() {
        const id = urlThreadId() || storedThreadId();
        return id ? `/chat/${id}` : '/chat';
    }

    function ensureDrawer() {
        if (drawer) return drawer;
        document.body.insertAdjacentHTML('beforeend', DRAWER_HTML(initialDrawerUrl()));
        drawer = document.getElementById('chat-drawer');
        if (window.htmx) window.htmx.process(drawer);
        bindDrawer(drawer);
        requestAnimationFrame(() => drawer.classList.remove('chat-drawer--opening'));
        return drawer;
    }

    function bindDrawer(d) {
        d.addEventListener('click', (e) => {
            const el = e.target.closest('[data-chat-action]');
            const action = el?.dataset.chatAction;
            if (!action) return;
            if (action === 'close') setState('');
            else if (action === 'toggle-fullscreen') {
                setState(d.dataset.state === 'fullscreen' ? 'drawer' : 'fullscreen');
            }
            /* open-thread is handled by a document-level capture listener below
               so it works from the standalone /chat list page too (where the
               drawer may not exist yet). */
        });

        const resizer = d.querySelector('.chat-drawer__resize');
        if (resizer) resizer.addEventListener('mousedown', startResize);

        /* Any htmx swap into the drawer body may bring in a thread view with
           data-thread-id — pick it up so refreshes / redirects stay in sync. */
        d.addEventListener('htmx:afterSwap', (e) => {
            if (e.target.classList?.contains('chat-drawer__body')) {
                const view = e.target.querySelector('[data-thread-id]');
                const id = view?.dataset.threadId;
                if (validId(id)) setThread(id);
                else setThread(null);
            }
            refreshThreadState(d);
            refreshDrawerTitle(d);
        });

        /* Optimistic lock: user hit send → assume generating until the next
           swap tells us otherwise. The server's uidx guard will reject a
           second send anyway, but the UI shouldn't invite the attempt. */
        d.addEventListener('htmx:beforeRequest', (e) => {
            if (e.target?.classList?.contains('chat-composer')) markGenerating(d);
        });
    }

    /* Infer generation state from the rendered message list.
       - "running" if the last message is from the user (assistant reply
         pending) or if any tool_use part has no following tool_result.
       - Server may override by setting data-chat-state on .chat-view--thread;
         terminal states (succeeded/failed/cancelled) are authoritative. */
    function refreshThreadState(root) {
        const views = (root || document).querySelectorAll?.('.chat-view--thread');
        if (!views) return;
        views.forEach((view) => {
            const serverState = view.getAttribute('data-chat-state');
            if (serverState === 'succeeded' || serverState === 'failed' || serverState === 'cancelled') {
                return;
            }
            const msgs = [...view.querySelectorAll('.chat-msg')];
            const last = msgs[msgs.length - 1];
            const lastIsUser = last?.classList.contains('chat-msg--user');
            const toolUseCount = view.querySelectorAll('.chat-msg__tool-use').length;
            const toolResultCount = view.querySelectorAll('.chat-msg__tool-result').length;
            const running = lastIsUser || toolUseCount > toolResultCount;
            view.setAttribute('data-chat-state', running ? 'running' : '');
        });
    }

    function markGenerating(scope) {
        const view = (scope || document).querySelector?.('.chat-view--thread');
        if (view) view.setAttribute('data-chat-state', 'running');
    }

    /* Mirror the active thread's title into drawer chrome. Cleared when the
       drawer shows the index (no thread-id view), so the title slot stays
       empty on the welcome page. Truncation is pure CSS. */
    function refreshDrawerTitle(d) {
        const slot = d.querySelector('.chat-drawer__title');
        if (!slot) return;
        const view = d.querySelector('.chat-view--thread[data-thread-title]');
        const title = view?.dataset.threadTitle?.trim() || '';
        slot.textContent = title;
        slot.dataset.empty = title ? '' : '1';
    }

    function setState(s) {
        localStorage.setItem(STORAGE_STATE, s);
        const btn = document.getElementById('chat-btn');
        if (btn) btn.setAttribute('aria-expanded', s !== '' ? 'true' : 'false');

        if (!drawer) return;
        drawer.dataset.state = s;
        drawer.hidden = s === '';
        document.documentElement.classList.toggle('chat-fullscreen', s === 'fullscreen');

        /* Closing drops the URL param so the next page load doesn't re-open. */
        if (s === '') setUrlThread(null);
    }

    function currentState() {
        return drawer?.dataset.state || '';
    }

    function startResize(e) {
        if (!drawer || drawer.dataset.state !== 'drawer') return;   /* don't resize in fullscreen */
        e.preventDefault();
        const startX = e.clientX;
        const startW = drawer.getBoundingClientRect().width;
        drawer.classList.add('chat-drawer--resizing');
        document.body.style.cursor = 'ew-resize';
        const onMove = (ev) => {
            const dx = startX - ev.clientX;                         /* drag left = wider */
            const w = Math.max(MIN_W, Math.min(MAX_W, startW + dx));
            document.documentElement.style.setProperty('--chat-drawer-w', w + 'px');
        };
        const onUp = () => {
            drawer.classList.remove('chat-drawer--resizing');
            document.body.style.cursor = '';
            document.removeEventListener('mousemove', onMove);
            document.removeEventListener('mouseup', onUp);
            const w = parseInt(
                getComputedStyle(document.documentElement).getPropertyValue('--chat-drawer-w'),
                10,
            );
            if (Number.isFinite(w)) localStorage.setItem(STORAGE_WIDTH, String(w));
        };
        document.addEventListener('mousemove', onMove);
        document.addEventListener('mouseup', onUp);
    }

    function toggle() {
        if (!drawer) {
            ensureDrawer();
            setState('drawer');
            return;
        }
        setState(currentState() === '' ? 'drawer' : '');
    }

    document.addEventListener('keydown', (e) => {
        if (e.key !== 'Escape' || !drawer || drawer.hidden) return;
        setState(currentState() === 'fullscreen' ? 'drawer' : '');
    });

    function bindTrigger() {
        const btn = document.getElementById('chat-btn');
        if (!btn || btn.dataset.chatBound) return;
        btn.dataset.chatBound = '1';
        btn.addEventListener('click', (e) => {
            e.preventDefault();
            toggle();
        });
    }

    /* On first load: URL param wins, then last-used state from localStorage. */
    function restoreOnLoad() {
        const urlId = urlThreadId();
        const savedState = localStorage.getItem(STORAGE_STATE) || '';
        const wantOpen = !!urlId || savedState === 'drawer' || savedState === 'fullscreen';
        if (!wantOpen) return;
        ensureDrawer();
        setState(savedState === 'fullscreen' ? 'fullscreen' : 'drawer');
    }

    /* --- Copy-to-clipboard affordances ----------------------------------
       Single delegated handler on the document: any element tagged
       data-chat-action="copy-msg" | "copy-code" triggers a clipboard write
       + a transient .is-copied class on the button for the confirm flash.
       Markdown source is held in data-md attributes on .chat-msg__text. */
    async function writeClipboard(text, btn) {
        try {
            await navigator.clipboard.writeText(text);
        } catch {
            /* Permission denied or insecure context — fall back to execCommand. */
            const ta = document.createElement('textarea');
            ta.value = text;
            ta.setAttribute('readonly', '');
            ta.style.position = 'fixed';
            ta.style.top = '-1000px';
            document.body.appendChild(ta);
            ta.select();
            try { document.execCommand('copy'); } catch { /* give up silently */ }
            document.body.removeChild(ta);
        }
        if (!btn) return;
        btn.classList.add('is-copied');
        clearTimeout(btn._copyTimer);
        btn._copyTimer = setTimeout(() => btn.classList.remove('is-copied'), 1200);
    }

    function copyMessage(btn) {
        const msg = btn.closest('.chat-msg');
        if (!msg) return;
        const parts = [...msg.querySelectorAll('.chat-msg__text[data-md]')]
            .map((el) => el.dataset.md)
            .filter(Boolean);
        if (!parts.length) return;
        writeClipboard(parts.join('\n\n'), btn);
    }

    function copyCode(btn) {
        const pre = btn.closest('pre');
        const code = pre?.querySelector('code') || pre;
        if (!code) return;
        writeClipboard(code.textContent || '', btn);
    }

    document.addEventListener('click', (e) => {
        const el = e.target.closest('[data-chat-action]');
        const action = el?.dataset.chatAction;
        if (action === 'copy-msg') { e.preventDefault(); copyMessage(el); }
        else if (action === 'copy-code') { e.preventDefault(); copyCode(el); }
    });

    /* Open a thread row in the drawer regardless of where it was clicked —
       inside the drawer's recent list, or on the standalone /chat index page.
       On the index page the drawer element may not exist yet, so we create
       it in capture phase before htmx's own click handler (bubble phase)
       resolves hx-target="#chat-drawer .chat-drawer__body". */
    document.addEventListener('click', (e) => {
        const el = e.target.closest?.('[data-chat-action="open-thread"]');
        if (!el) return;
        const id = el.dataset.threadId;
        if (!validId(id)) return;
        ensureDrawer();
        if (currentState() === '') setState('drawer');
        setThread(id);
        drawer?.querySelectorAll('details[open]').forEach((det) => { det.open = false; });
    }, true /* capture: run before htmx's bubble-phase handler */);

    /* Client-side filter for the index page's chat list. Input is marked with
       data-chat-search; rows with a case-insensitive title match stay visible,
       others get hidden via a .is-filtered class. Empty-state message toggles
       when all rows are hidden. */
    function runChatSearch(input) {
        const root = input.closest('.chat-view--index') || document;
        const q = (input.value || '').trim().toLowerCase();
        const rows = root.querySelectorAll('.chat-thread-row');
        let visible = 0;
        rows.forEach((row) => {
            const title = row.querySelector('.chat-thread-row__title')?.textContent?.toLowerCase() || '';
            const hit = !q || title.includes(q);
            row.classList.toggle('is-filtered', !hit);
            if (hit) visible += 1;
        });
        const empty = root.querySelector('[data-chat-search-empty]');
        if (empty) empty.hidden = visible !== 0 || !q;
    }
    document.addEventListener('input', (e) => {
        const el = e.target.closest?.('[data-chat-search]');
        if (el) runChatSearch(el);
    });

    /* Clicking a sidebar nav link while the drawer is fullscreen should demote
       the drawer back to normal width — the user is mid-conversation, we just
       don't want the drawer covering the page they're navigating to. The click
       is not preventDefault'd: htmx picks up the navigation as usual. */
    document.addEventListener('click', (e) => {
        const link = e.target.closest?.('.sidebar__link');
        if (!link || !drawer) return;
        if (drawer.dataset.state === 'fullscreen') setState('drawer');
    }, true /* capture: run before htmx so the width change starts transitioning
                alongside the page swap instead of after it lands */);

    /* --- Relative timestamps -------------------------------------------
       Template renders <time data-chat-time="<RFC3339>">raw</time>; we
       reformat to "just now / 2m ago / yesterday / Mar 3" on every pass
       and on a 30s tick so "2m ago" doesn't go stale. */
    function formatRelative(iso) {
        const t = Date.parse(iso);
        if (Number.isNaN(t)) return iso;
        const diffMs = Date.now() - t;
        const diffSec = Math.round(diffMs / 1000);
        if (diffSec < 5) return 'just now';
        if (diffSec < 60) return `${diffSec}s ago`;
        const diffMin = Math.round(diffSec / 60);
        if (diffMin < 60) return `${diffMin}m ago`;
        const diffHr = Math.round(diffMin / 60);
        if (diffHr < 24) return `${diffHr}h ago`;
        const then = new Date(t);
        const now = new Date();
        const sameYear = then.getFullYear() === now.getFullYear();
        const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
        const startOfThen = new Date(then.getFullYear(), then.getMonth(), then.getDate()).getTime();
        const dayDiff = Math.round((startOfToday - startOfThen) / 86400000);
        if (dayDiff === 1) return 'yesterday';
        if (dayDiff < 7) return `${dayDiff}d ago`;
        return then.toLocaleDateString(undefined, sameYear
            ? { month: 'short', day: 'numeric' }
            : { year: 'numeric', month: 'short', day: 'numeric' });
    }

    function refreshTimestamps(root) {
        (root || document).querySelectorAll?.('[data-chat-time]').forEach((el) => {
            const iso = el.dataset.chatTime;
            if (!iso) return;
            const text = formatRelative(iso);
            if (el.textContent !== text) el.textContent = text;
            if (!el.dataset.chatTimeTitleBound) {
                el.dataset.chatTimeTitleBound = '1';
                try {
                    el.title = new Date(iso).toLocaleString();
                } catch { /* keep RFC3339 title from the template */ }
            }
        });
    }
    setInterval(() => refreshTimestamps(document), 30000);

    /* Inject copy buttons on code fences rendered inside chat bubbles. Idempotent:
       skips any <pre> already marked. Runs after DOM-content and every htmx swap. */
    function injectCodeCopyButtons(root) {
        const scope = root || document;
        scope.querySelectorAll('.chat-msg__text pre').forEach((pre) => {
            if (pre.dataset.chatCopyBound === '1') return;
            pre.dataset.chatCopyBound = '1';
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.className = 'chat-msg__code-copy';
            btn.setAttribute('data-chat-action', 'copy-code');
            btn.setAttribute('aria-label', 'Copy code');
            btn.title = 'Copy code';
            btn.innerHTML =
                '<uk-icon class="chat-msg__copy-icon" icon="copy" ratio="0.7"></uk-icon>' +
                '<uk-icon class="chat-msg__copy-check" icon="check" ratio="0.7"></uk-icon>';
            pre.appendChild(btn);
        });
    }

    document.addEventListener('DOMContentLoaded', () => {
        bindTrigger();
        restoreOnLoad();
        refreshThreadState(document);
        injectCodeCopyButtons(document);
        refreshTimestamps(document);
        if (drawer) refreshDrawerTitle(drawer);
    });
    document.body.addEventListener('htmx:afterSettle', () => {
        bindTrigger();
        refreshThreadState(document);
        injectCodeCopyButtons(document);
        refreshTimestamps(document);
        if (drawer) refreshDrawerTitle(drawer);
    });

    /* The per-thread SSE stream emits `chat-toast` for terminal failure /
       cancellation of a completion (see http/html/chat/views/stream.rs).
       htmx-sse fires `htmx:sseMessage` for every named event; we forward
       the JSON payload to the global toast helper. */
    document.body.addEventListener('htmx:sseMessage', (e) => {
        if (e.detail?.type !== 'chat-toast') return;
        let payload;
        try { payload = JSON.parse(e.detail.data); }
        catch { return; }
        if (typeof window.toast !== 'function') return;
        window.toast(payload.level || 'error', payload.title, payload.body);
    });
    /* Standalone /chat/:id page: no drawer, but the composer form still lives
       on the page and posts via htmx. Lock optimistically the same way. */
    document.body.addEventListener('htmx:beforeRequest', (e) => {
        if (e.target?.classList?.contains('chat-composer')) markGenerating(document);
    });
})();
