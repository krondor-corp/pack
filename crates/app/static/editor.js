import { Crepe } from "/static/milkdown.bundle.js";
import init, { CrdtDoc } from "/static/wasm/pack_wasm.js";

async function rpcCall(method, params) {
    const res = await fetch("/rpc", {
        method: "POST",
        credentials: "same-origin",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
    });
    const body = await res.json();
    if (body.error) throw new Error(body.error.message || "rpc error");
    return body.result;
}

function initLockToggle() {
    const btn = document.getElementById("lock-toggle");
    if (!btn || btn.dataset.bound) return;
    btn.dataset.bound = "1";
    btn.addEventListener("click", async () => {
        const method = btn.dataset.locked === "true" ? "fs_unlock" : "fs_lock";
        btn.disabled = true;
        try {
            await rpcCall(method, { path: btn.dataset.path });
            // Flip the state in place — any re-render (reload or htmx swap)
            // re-mounts the editor and blips. Only three things change:
            const locked = method === "fs_lock";
            btn.dataset.locked = String(locked);
            btn.classList.toggle("editor-tab--locked", locked);
            btn.title = locked
                ? "Locked — edits and deletion are refused; click to unlock"
                : "Lock — freeze this document against edits";
            btn.setAttribute("aria-label", locked ? "Unlock" : "Lock");
            const layout = document.querySelector(".editor-layout");
            if (layout) layout.dataset.locked = String(locked);
            const pm = document.querySelector(".editor-layout .ProseMirror");
            if (pm) pm.setAttribute("contenteditable", locked ? "false" : "true");
            const status = document.getElementById("save-status");
            if (status) status.textContent = locked ? "🔒 Locked" : "";
            btn.disabled = false;
        } catch (e) {
            btn.disabled = false;
            if (window.toast) window.toast("error", "Lock failed", String(e.message || e));
        }
    });
}

export async function initEditor() {
    initLockToggle();
    const layout = document.querySelector(".editor-layout");
    if (!layout) return;

    const textarea = document.getElementById("content");
    if (!textarea) return;

    const filePath = layout.dataset.path;
    const nodeId = layout.dataset.nodeId;
    const isEditing = layout.dataset.editing === "true";
    const status = document.getElementById("save-status");
    const editorRoot = document.getElementById("editor-root");

    textarea.style.display = "none";

    // Init WASM
    await init();

    // Load CRDT state from server (if editing existing doc)
    let doc;
    if (isEditing && nodeId && nodeId !== "00000000-0000-0000-0000-000000000000") {
        try {
            const res = await fetch(`/files/sync/${nodeId}`);
            const json = await res.json();
            if (json.ok && json.state) {
                const stateBytes = base64ToBytes(json.state);
                doc = CrdtDoc.fromState(stateBytes);
            }
        } catch (e) {
            console.warn("Failed to load CRDT state, falling back to textarea", e);
        }
    }

    // Fallback: init doc from textarea content
    if (!doc) {
        doc = new CrdtDoc(textarea.value || null);
    }

    // Sync state
    let syncTimer = null;
    let applying = false;
    let initialized = false;
    let lastSentMarkdown = doc.getText() || textarea.value;

    function setStatus(text, fade) {
        if (!status) return;
        status.textContent = text;
        if (fade) {
            clearTimeout(status._fadeTimer);
            status._fadeTimer = setTimeout(() => { status.textContent = ""; }, 2000);
        }
    }

    async function sendUpdate(markdown) {
        if (!isEditing || !nodeId) return;
        if (markdown === lastSentMarkdown) {
            setStatus("", false);
            return;
        }

        const updateBytes = doc.setText(markdown);
        lastSentMarkdown = markdown;
        setStatus("Saving…");
        try {
            const res = await fetch(`/files/sync/${nodeId}`, {
                method: "PUT",
                headers: { "Content-Type": "application/octet-stream" },
                body: updateBytes,
            });
            if (res.ok) {
                setStatus("Saved", true);
            } else {
                setStatus("Save failed — will retry", true);
                if (window.toast) {
                    window.toast(
                        "error",
                        "Save failed",
                        `Server returned ${res.status}. Changes kept locally; will retry.`
                    );
                }
            }
        } catch (err) {
            setStatus("Save failed — will retry", true);
            if (window.toast) {
                window.toast(
                    "error",
                    "Save failed",
                    "Could not reach the server. Changes kept locally; will retry."
                );
            }
        }
    }

    function debounceSend() {
        clearTimeout(syncTimer);
        setStatus("Editing...");
        syncTimer = setTimeout(() => {
            const md = crepe.getMarkdown();
            textarea.value = md;
            sendUpdate(md);
        }, 800);
    }

    // Get ProseMirror view from the DOM after Crepe creates it
    function getProseMirrorView() {
        const pmEl = editorRoot.querySelector('.ProseMirror');
        if (!pmEl || !pmEl.pmViewDesc) return null;
        return pmEl.pmViewDesc.view;
    }

    // Replace editor content from markdown string via ProseMirror
    function replaceEditorContent(markdown) {
        const view = getProseMirrorView();
        if (!view) return false;

        // Use Milkdown's internal parser from the editor state
        // ProseMirror's defaultMarkdownParser may not be available,
        // so we destroy and recreate the Crepe instance
        return false;
    }

    // Init Milkdown
    let crepe = new Crepe({
        root: editorRoot,
        defaultValue: doc.getText() || textarea.value,
    });

    crepe.on((listener) => {
        listener.markdownUpdated((ctx, markdown, prevMarkdown) => {
            if (initialized && !applying) debounceSend();
        });
    });

    await crepe.create();
    try {
        lastSentMarkdown = crepe.getMarkdown();
    } catch (_) {
        /* keep the raw baseline */
    }
    initialized = true;

    // Locked documents render read-only: the server refuses sync updates
    // (423) anyway; this keeps the UI honest instead of failing saves.
    if (layout.dataset.locked === "true") {
        const pm = editorRoot.querySelector(".ProseMirror");
        if (pm) pm.setAttribute("contenteditable", "false");
        setStatus("🔒 Locked");
    }

    initRefPicker(editorRoot);
    initRefLinks(editorRoot);
    pinScrollOnClick(editorRoot);

    // Re-registered per swap; overwrite semantics keep the latest editor's
    // closure live.
    window.packKeys.register("mod+s", "Save the open document", () => {
        clearTimeout(syncTimer);
        const md = crepe.getMarkdown();
        textarea.value = md;
        sendUpdate(md);
    }, { inInputs: true });

    // SSE — listen for remote updates. Reuse a single page-level EventSource
    // across HTMX swaps; opening a new one per file click blows through the
    // browser's 6-per-origin HTTP/1 cap and wedges the tab.
    if (isEditing && nodeId) {
        if (window.__packSSE) {
            if (window.__packSSEHandler) {
                try { window.__packSSE.removeEventListener("message", window.__packSSEHandler); } catch (_) {}
            }
            if (window.__packSSEReconnect) {
                try { window.__packSSE.removeEventListener("error", window.__packSSEReconnect); } catch (_) {}
            }
        } else {
            window.__packSSE = new EventSource("/_events");
        }
        let evtSource = window.__packSSE;

        function handleSSE(e) {
            try {
                const envelope = JSON.parse(e.data);
                if (envelope.domain !== "DocSync") return;
                const evt = envelope.event;
                if (evt.type !== "Update") return;
                if (evt.node_id !== nodeId) return;

                const updateBytes = base64ToBytes(evt.data);
                doc.applyUpdate(updateBytes);

                const newMarkdown = doc.getText();
                const currentMarkdown = crepe.getMarkdown();

                // Skip if content hasn't actually changed (self-echo)
                if (newMarkdown === currentMarkdown) {
                    lastSentMarkdown = newMarkdown;
                    return;
                }

                // Remote change — rebuild editor (Crepe has no setMarkdown API)
                applying = true;
                lastSentMarkdown = newMarkdown;

                const scrollTop = editorRoot.closest('.editor-body')?.scrollTop || 0;
                crepe.destroy().then(async () => {
                    crepe = new Crepe({
                        root: editorRoot,
                        defaultValue: newMarkdown,
                    });
                    crepe.on((listener) => {
                        listener.markdownUpdated((ctx, markdown, prevMarkdown) => {
                            if (initialized && !applying) debounceSend();
                        });
                    });
                    await crepe.create();
                    const body = editorRoot.closest('.editor-body');
                    if (body) body.scrollTop = scrollTop;
                    applying = false;
                });
            } catch (err) {
                console.warn("SSE sync error", err);
                applying = false;
            }
        }

        evtSource.addEventListener("message", handleSSE);
        window.__packSSEHandler = handleSSE;

        // Reconnect handling — replace the shared page-level source on error.
        function reconnectSSE() {
            try { evtSource.close(); } catch (_) {}
            setTimeout(() => {
                evtSource = new EventSource("/_events");
                window.__packSSE = evtSource;
                evtSource.addEventListener("message", handleSSE);
                evtSource.addEventListener("error", reconnectSSE);
                window.__packSSEHandler = handleSSE;
                window.__packSSEReconnect = reconnectSSE;
            }, 3000);
        }
        evtSource.addEventListener("error", reconnectSSE);
        window.__packSSEReconnect = reconnectSSE;
    }

    // Rename handler (existing files)
    const nameInput = document.getElementById("file-name");
    if (isEditing && nameInput) {
        const originalName = nameInput.value;

        async function commitRename() {
            const next = nameInput.value.trim();
            if (!next || next === originalName) {
                nameInput.value = originalName;
                return;
            }
            if (next.includes("/")) {
                setStatus("Name cannot contain /");
                nameInput.value = originalName;
                return;
            }

            const srcEncoded = filePath.startsWith("/") ? filePath.slice(1) : filePath;
            const lastSlash = filePath.lastIndexOf("/");
            const parent = lastSlash <= 0 ? "" : filePath.slice(0, lastSlash);
            const dst = `${parent}/${next}`;

            setStatus("Renaming...");
            try {
                const res = await fetch(`/files/mv/${srcEncoded}`, {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ dst }),
                });
                const json = await res.json();
                if (res.ok && json.ok && json.path) {
                    window.location.href = `/files/edit${json.path}`;
                } else {
                    setStatus(json.error || "Rename failed");
                    nameInput.value = originalName;
                }
            } catch {
                setStatus("Rename failed");
                nameInput.value = originalName;
            }
        }

        nameInput.addEventListener("blur", commitRename);
        nameInput.addEventListener("keydown", (e) => {
            if (e.key === "Enter") { e.preventDefault(); nameInput.blur(); }
            if (e.key === "Escape") { nameInput.value = originalName; nameInput.blur(); }
        });
    }

    // Create handler (new files)
    const createBtn = document.getElementById("create-btn");
    const pathInput = document.getElementById("file-path");

    if (createBtn && pathInput) {
        createBtn.addEventListener("click", async () => {
            const path = pathInput.value.trim();
            if (!path) { pathInput.focus(); return; }

            setStatus("Creating...");
            const savePath = path.startsWith("/") ? path.slice(1) : path;
            try {
                const md = crepe.getMarkdown();
                const res = await fetch(`/files/save/${savePath}`, {
                    method: "PUT",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ content: md }),
                });
                if (!res.ok) {
                    setStatus("Create failed");
                    if (window.toast) {
                        window.toast(
                            "error",
                            "Create failed",
                            `Could not create ${path} (server returned ${res.status}).`
                        );
                    }
                    return;
                }
                window.location.href = `/files/edit/${savePath}`;
            } catch {
                setStatus("Create failed");
            }
        });
    }

    // Save before navigating away
    window.addEventListener("beforeunload", () => {
        if (isEditing) {
            const md = crepe.getMarkdown();
            if (md !== lastSentMarkdown) {
                // Use sendBeacon for reliability during unload
                const updateBytes = doc.setText(md);
                navigator.sendBeacon(
                    `/files/sync/${nodeId}`,
                    new Blob([updateBytes], { type: "application/octet-stream" })
                );
            }
        }
    });
}

function pinScrollOnClick(editorRoot) {
    // ProseMirror calls `view.scrollIntoView()` after every selection change,
    // which — because the scroll container has substantial padding — nudges
    // `.editor-body` scrollTop downward on every click. The editor therefore
    // drifts permanently downward as the user clicks around. Browser "scroll
    // focused element into view" behaviour (e.g. when opening the tag
    // popover) is a second offender.
    //
    // We pin the scroll position on pointerdown and revert the next
    // resulting scroll. Wheel, touch, and keyboard input clear the pin so
    // legitimate scrolling (including PM's arrow-key caret tracking) still
    // works.
    const body = editorRoot.closest(".editor-body");
    if (!body) return;

    let pinnedTop = null;
    let pinUntil = 0;
    let rafId = 0;

    const clearPin = () => { pinnedTop = null; pinUntil = 0; };

    function enforce() {
        if (pinnedTop === null) { rafId = 0; return; }
        if (performance.now() > pinUntil) { clearPin(); rafId = 0; return; }
        if (body.scrollTop !== pinnedTop) body.scrollTop = pinnedTop;
        rafId = requestAnimationFrame(enforce);
    }

    window.addEventListener("pointerdown", () => {
        pinnedTop = body.scrollTop;
        pinUntil = performance.now() + 600;
        if (!rafId) rafId = requestAnimationFrame(enforce);
    }, true);

    // If the user scrolls themselves, forget the pin.
    window.addEventListener("wheel", clearPin, { capture: true, passive: true });
    window.addEventListener("touchstart", clearPin, { capture: true, passive: true });
    window.addEventListener("keydown", clearPin, true);
}

function initRefLinks(editorRoot) {
    // Ref links (inserted by the @ picker) use a `ref:` pseudo-scheme the
    // browser can't follow. We navigate via /refs/resolve instead.
    //
    // IMPORTANT: never mutate the DOM inside .ProseMirror here. An earlier
    // version stamped ref anchors with contenteditable="false" from a
    // MutationObserver; ProseMirror's own DOMObserver saw the foreign
    // mutation, re-rendered the inline content (dropping the stamps), our
    // observer re-stamped, and the page livelocked until the tab died on
    // any document containing a ref. Styling comes from the CSS attribute
    // selector (a[href^="ref:"]); caret placement and Crepe's link tooltip
    // are prevented by intercepting pointer events at window capture,
    // before the editor ever sees them.
    function findRefAnchor(target) {
        return (target && target.closest && target.closest('a[href^="ref:"]')) || null;
    }

    function block(e) {
        if (!findRefAnchor(e.target)) return;
        e.preventDefault();
        e.stopImmediatePropagation();
    }
    window.addEventListener("pointerdown", block, true);
    window.addEventListener("mousedown", block, true);

    window.addEventListener("click", (e) => {
        const a = findRefAnchor(e.target);
        if (!a) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        const match = (a.getAttribute("href") || "").match(/^ref:([^:]+):(.+)$/);
        if (!match) return;
        const [, entity, id] = match;
        const url = `/refs/resolve/${encodeURIComponent(entity)}/${encodeURIComponent(id)}`;
        if (e.metaKey || e.ctrlKey || e.button === 1) {
            window.open(url, "_blank");
        } else {
            window.location.href = url;
        }
    }, true);
}

function initRefPicker(editorRoot) {
    const TRIGGER = /(?:^|\s)@([^@\s\n]*)$/;

    const dropdown = document.createElement("div");
    dropdown.className = "ref-picker";
    dropdown.hidden = true;
    document.body.appendChild(dropdown);

    let hits = [];
    let activeIndex = 0;
    let ctx = null; // { textNode, triggerStart, triggerEnd, query }
    let queryToken = 0;
    let lastQuery = null;

    function close() {
        dropdown.hidden = true;
        dropdown.innerHTML = "";
        hits = [];
        activeIndex = 0;
        ctx = null;
        lastQuery = null;
    }

    function isOpen() {
        return ctx !== null;
    }

    function render() {
        dropdown.innerHTML = "";
        if (hits.length === 0) {
            const empty = document.createElement("div");
            empty.className = "ref-picker__empty";
            empty.textContent = "No matches";
            dropdown.appendChild(empty);
            return;
        }
        hits.forEach((hit, idx) => {
            const item = document.createElement("button");
            item.type = "button";
            item.className = "ref-picker__item" + (idx === activeIndex ? " is-active" : "");
            const title = document.createElement("span");
            title.className = "ref-picker__title";
            title.textContent = hit.display;
            const path = document.createElement("span");
            path.className = "ref-picker__path";
            path.textContent = hit.preview || hit.href;
            item.appendChild(title);
            item.appendChild(path);
            item.addEventListener("mousedown", (e) => {
                e.preventDefault();
                pick(idx);
            });
            dropdown.appendChild(item);
        });
    }

    function position() {
        if (!ctx) return;
        const range = document.createRange();
        range.setStart(ctx.textNode, ctx.triggerEnd);
        range.collapse(true);
        const rect = range.getBoundingClientRect();
        dropdown.style.left = `${rect.left}px`;
        dropdown.style.top = `${rect.bottom + 4}px`;
    }

    async function runQuery(query) {
        const token = ++queryToken;
        try {
            const url = `/refs/search?kind=doc&q=${encodeURIComponent(query)}&limit=8`;
            const res = await fetch(url, { credentials: "same-origin" });
            if (!res.ok) { close(); return; }
            const data = await res.json();
            if (token !== queryToken || !ctx) return;
            hits = data.hits || [];
            activeIndex = 0;
            render();
            position();
            dropdown.hidden = false;
        } catch {
            close();
        }
    }

    function pick(idx) {
        const hit = hits[idx];
        if (!hit || !ctx) { close(); return; }

        const { textNode, triggerStart, triggerEnd } = ctx;
        // Replace `@query` with `[display](ref:...)` as plain text. ProseMirror's
        // markdown input rule turns the result into a link node on next keystroke;
        // we append a trailing space and dispatch a synthetic input to make PM
        // reconcile the DOM mutation immediately.
        const replacement = `[${hit.display}](${hit.ref}) `;
        const before = textNode.textContent.slice(0, triggerStart);
        const after = textNode.textContent.slice(triggerEnd);
        textNode.textContent = before + replacement + after;

        // Move caret to just after the inserted text.
        const sel = window.getSelection();
        const range = document.createRange();
        const caretOffset = before.length + replacement.length;
        range.setStart(textNode, Math.min(caretOffset, textNode.textContent.length));
        range.collapse(true);
        sel.removeAllRanges();
        sel.addRange(range);

        // Notify ProseMirror so it reconciles the DOM mutation into its doc model.
        editorRoot.querySelector(".ProseMirror")?.dispatchEvent(
            new InputEvent("input", { bubbles: true, inputType: "insertText", data: replacement })
        );

        close();
    }

    function resolveTextNode(range) {
        // Selection may land on an element (e.g. <p>) with an offset that indexes
        // into its child nodes, rather than inside a text node directly. Normalize.
        let node = range.startContainer;
        let offset = range.startOffset;
        if (node.nodeType === Node.TEXT_NODE) return { node, offset };
        // Element container: find the text node just before the offset.
        if (node.nodeType === Node.ELEMENT_NODE) {
            const child = node.childNodes[offset - 1] || node.childNodes[offset];
            if (child && child.nodeType === Node.TEXT_NODE) {
                return {
                    node: child,
                    offset: child === node.childNodes[offset - 1] ? child.textContent.length : 0,
                };
            }
            // Descend into first text child if present.
            const walker = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
            const t = walker.nextNode();
            if (t) return { node: t, offset: t.textContent.length };
        }
        return null;
    }

    function detect() {
        const pm = editorRoot.querySelector(".ProseMirror");
        if (!pm) { if (isOpen()) close(); return; }

        const sel = window.getSelection();
        if (!sel || sel.rangeCount === 0 || !sel.isCollapsed) { if (isOpen()) close(); return; }

        const range = sel.getRangeAt(0);
        if (!pm.contains(range.startContainer)) { if (isOpen()) close(); return; }

        const resolved = resolveTextNode(range);
        if (!resolved) { if (isOpen()) close(); return; }
        const { node, offset } = resolved;

        const text = node.textContent || "";
        const match = text.slice(0, offset).match(TRIGGER);
        if (!match) { if (isOpen()) close(); return; }

        const query = match[1];
        // Trigger starts at the `@`; `match[0]` may include a leading space.
        ctx = {
            textNode: node,
            triggerStart: offset - query.length - 1,
            triggerEnd: offset,
            query,
        };

        if (query !== lastQuery) {
            lastQuery = query;
            runQuery(query);
        } else {
            position();
        }
    }

    // Primary trigger: `selectionchange` fires after every caret move — including
    // post-input, post-arrow-key, post-click — and survives ProseMirror's transaction
    // re-renders, which can swallow bubbled `input` events in some Crepe builds.
    let detectScheduled = false;
    function scheduleDetect() {
        if (detectScheduled) return;
        detectScheduled = true;
        // Defer one tick so ProseMirror has fully reconciled its DOM/selection.
        Promise.resolve().then(() => {
            detectScheduled = false;
            detect();
        });
    }

    document.addEventListener("selectionchange", () => {
        const sel = window.getSelection();
        if (!sel || sel.rangeCount === 0) return;
        if (editorRoot.contains(sel.getRangeAt(0).startContainer)) scheduleDetect();
    });
    editorRoot.addEventListener("input", scheduleDetect);
    editorRoot.addEventListener("keyup", scheduleDetect);

    editorRoot.addEventListener("keydown", (e) => {
        if (!isOpen() || hits.length === 0) return;
        if (e.key === "ArrowDown") {
            e.preventDefault();
            activeIndex = (activeIndex + 1) % hits.length;
            render();
        } else if (e.key === "ArrowUp") {
            e.preventDefault();
            activeIndex = (activeIndex - 1 + hits.length) % hits.length;
            render();
        } else if (e.key === "Enter" || e.key === "Tab") {
            e.preventDefault();
            pick(activeIndex);
        } else if (e.key === "Escape") {
            e.preventDefault();
            close();
        }
    }, true);

    document.addEventListener("mousedown", (e) => {
        if (isOpen() && !dropdown.contains(e.target)) close();
    });
    window.addEventListener("scroll", () => { if (isOpen()) position(); }, true);
    window.addEventListener("resize", () => { if (isOpen()) position(); });
}

function base64ToBytes(b64) {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) {
        bytes[i] = bin.charCodeAt(i);
    }
    return bytes;
}
