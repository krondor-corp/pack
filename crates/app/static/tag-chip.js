// Tag chip input — attaches to a host element with a data-node-id attribute.
// Shows currently-applied tags as chips, with a trigger button that opens a
// multi-select dropdown (search at top, full tag list with checkmarks on
// applied tags). Changes persist via POST /tags/for/:node_id.
//
// Usage (from page JS):
//   import { initTagChip } from "/static/tag-chip.js";
//   initTagChip(document.getElementById("editor-metadata"), nodeId);
//
// The host element's existing content is replaced.

const SEARCH_DEBOUNCE_MS = 120;

export async function initTagChip(host, nodeId) {
    if (!host || !nodeId) return;

    host.hidden = false;
    host.innerHTML = `
        <div class="tag-chip-input">
            <div class="tag-chip-input__chips" data-role="chips"></div>
            <div class="tag-chip-input__trigger-wrap">
                <button type="button"
                        class="tag-chip-input__trigger"
                        aria-haspopup="listbox"
                        aria-expanded="false"
                        data-role="trigger">
                    <span class="tag-chip-input__trigger-icon" aria-hidden="true">+</span>
                    <span class="tag-chip-input__trigger-label">Add tag</span>
                </button>
                <div class="tag-chip-input__popover" data-role="popover" hidden>
                    <div class="tag-chip-input__search">
                        <input type="text"
                               class="tag-chip-input__text"
                               placeholder="Filter tags…"
                               autocomplete="off"
                               spellcheck="false"
                               data-role="input" />
                    </div>
                    <div class="tag-chip-input__options" data-role="options" role="listbox"></div>
                    <div class="tag-chip-input__empty-hint" data-role="empty-hint" hidden>
                        No matching tags. <a href="/settings/tags">Create one</a>.
                    </div>
                </div>
            </div>
            <span class="tag-chip-input__status" data-role="status"></span>
        </div>
    `;

    const chips = host.querySelector('[data-role="chips"]');
    const trigger = host.querySelector('[data-role="trigger"]');
    const popover = host.querySelector('[data-role="popover"]');
    const input = host.querySelector('[data-role="input"]');
    const options = host.querySelector('[data-role="options"]');
    const emptyHint = host.querySelector('[data-role="empty-hint"]');
    const status = host.querySelector('[data-role="status"]');

    /** @type {Map<string, {name: string, color: string, description?: string}>} */
    const current = new Map();
    /** @type {Array<{name: string, color: string, description?: string}>} */
    let allTags = [];
    let activeIndex = -1;
    let searchTimer = null;

    function setStatus(text, kind) {
        status.textContent = text || "";
        status.dataset.kind = kind || "";
    }

    function renderChips() {
        chips.innerHTML = "";
        if (current.size === 0) {
            const empty = document.createElement("span");
            empty.className = "tag-chip-input__empty";
            empty.textContent = "No tags applied.";
            chips.appendChild(empty);
            return;
        }
        for (const [name, meta] of current) {
            const el = document.createElement("span");
            el.className = "tag-chip tag-chip--removable";
            el.innerHTML = `
                <span class="tag-chip__dot" style="background: ${escapeAttr(meta.color || '#64748b')}"></span>
                <span class="tag-chip__name">${escapeText(name)}</span>
                <button type="button" class="tag-chip__remove" aria-label="Remove ${escapeAttr(name)}">&times;</button>
            `;
            el.querySelector(".tag-chip__remove").addEventListener("click", () => removeTag(name));
            chips.appendChild(el);
        }
    }

    function filteredOptions() {
        const q = input.value.trim().toLowerCase();
        if (!q) return allTags;
        return allTags.filter((t) => t.name.toLowerCase().includes(q));
    }

    function renderOptions() {
        options.innerHTML = "";
        const list = filteredOptions();
        if (list.length === 0) {
            emptyHint.hidden = false;
            activeIndex = -1;
            return;
        }
        emptyHint.hidden = true;
        list.forEach((t, i) => {
            const applied = current.has(t.name);
            const row = document.createElement("button");
            row.type = "button";
            row.className = "tag-chip-input__option";
            row.setAttribute("role", "option");
            row.setAttribute("aria-selected", applied ? "true" : "false");
            row.dataset.name = t.name;
            row.dataset.color = t.color;
            row.dataset.index = String(i);
            row.innerHTML = `
                <span class="tag-chip__dot" style="background: ${escapeAttr(t.color)}"></span>
                <span class="tag-chip-input__option-name">${escapeText(t.name)}</span>
                ${t.description ? `<span class="tag-chip-input__option-desc">${escapeText(t.description)}</span>` : ""}
                <span class="tag-chip-input__check" aria-hidden="true">${applied ? "✓" : ""}</span>
            `;
            row.addEventListener("mousedown", (e) => {
                e.preventDefault();
                toggleTag({ name: t.name, color: t.color });
            });
            options.appendChild(row);
        });
        if (activeIndex < 0 || activeIndex >= list.length) activeIndex = 0;
        updateActiveOption();
    }

    function updateActiveOption() {
        const items = options.querySelectorAll(".tag-chip-input__option");
        items.forEach((el, i) => {
            el.classList.toggle("tag-chip-input__option--active", i === activeIndex);
            if (i === activeIndex) el.scrollIntoView({ block: "nearest" });
        });
    }

    function openPopover() {
        if (!popover.hidden) return;
        popover.hidden = false;
        trigger.setAttribute("aria-expanded", "true");
        input.value = "";
        renderOptions();
        // Defer focus so click doesn't immediately blur
        setTimeout(() => input.focus({ preventScroll: true }), 0);
        document.addEventListener("mousedown", outsideClick, true);
        document.addEventListener("keydown", escapeKey, true);
    }

    function closePopover() {
        if (popover.hidden) return;
        popover.hidden = true;
        trigger.setAttribute("aria-expanded", "false");
        activeIndex = -1;
        document.removeEventListener("mousedown", outsideClick, true);
        document.removeEventListener("keydown", escapeKey, true);
    }

    function outsideClick(e) {
        if (!host.contains(e.target)) closePopover();
    }

    function escapeKey(e) {
        if (e.key === "Escape") {
            e.stopPropagation();
            closePopover();
            trigger.focus();
        }
    }

    async function loadAllTags() {
        try {
            const res = await fetch(`/tags/search?q=&limit=500`, { credentials: "same-origin" });
            if (res.ok) {
                const json = await res.json();
                if (Array.isArray(json)) allTags = json;
            }
        } catch (_e) {
            allTags = [];
        }
    }

    async function save() {
        const names = [...current.keys()];
        const body = new URLSearchParams();
        for (const n of names) body.append("tags", n);
        setStatus("Saving…", "pending");
        try {
            const res = await fetch(`/tags/for/${nodeId}`, {
                method: "POST",
                credentials: "same-origin",
                headers: { "Content-Type": "application/x-www-form-urlencoded" },
                body: body.toString(),
            });
            if (!res.ok) {
                const text = await res.text();
                setStatus(`Couldn't save: ${text}`, "error");
                return false;
            }
            setStatus("Saved", "ok");
            setTimeout(() => setStatus("", ""), 1500);
            return true;
        } catch (e) {
            setStatus(`Couldn't save: ${e.message}`, "error");
            return false;
        }
    }

    async function toggleTag(meta) {
        if (current.has(meta.name)) {
            await removeTag(meta.name);
        } else {
            await addTag(meta);
        }
        renderOptions();
    }

    async function addTag(meta) {
        if (current.has(meta.name)) return;
        current.set(meta.name, { name: meta.name, color: meta.color });
        renderChips();
        const ok = await save();
        if (!ok) {
            current.delete(meta.name);
            renderChips();
        }
    }

    async function removeTag(name) {
        if (!current.has(name)) return;
        const prev = current.get(name);
        current.delete(name);
        renderChips();
        const ok = await save();
        if (!ok) {
            current.set(name, prev);
            renderChips();
        }
    }

    trigger.addEventListener("click", (e) => {
        e.preventDefault();
        if (popover.hidden) {
            openPopover();
        } else {
            closePopover();
        }
    });

    input.addEventListener("input", () => {
        clearTimeout(searchTimer);
        searchTimer = setTimeout(() => {
            activeIndex = 0;
            renderOptions();
        }, SEARCH_DEBOUNCE_MS);
    });

    input.addEventListener("keydown", (e) => {
        const items = options.querySelectorAll(".tag-chip-input__option");
        if (e.key === "ArrowDown") {
            e.preventDefault();
            if (items.length === 0) return;
            activeIndex = (activeIndex + 1) % items.length;
            updateActiveOption();
        } else if (e.key === "ArrowUp") {
            e.preventDefault();
            if (items.length === 0) return;
            activeIndex = (activeIndex - 1 + items.length) % items.length;
            updateActiveOption();
        } else if (e.key === "Enter") {
            if (activeIndex >= 0 && items[activeIndex]) {
                e.preventDefault();
                const el = items[activeIndex];
                toggleTag({ name: el.dataset.name, color: el.dataset.color });
            }
        }
    });

    // Load initial tags on the document + the full tag list
    await loadAllTags();
    try {
        const res = await fetch(`/tags/for/${nodeId}`, { credentials: "same-origin" });
        if (res.ok) {
            const names = await res.json();
            if (Array.isArray(names) && names.length) {
                const byName = new Map(allTags.map((t) => [t.name, t]));
                for (const name of names) {
                    const meta = byName.get(name) || { name, color: "#64748b" };
                    current.set(name, { name: meta.name, color: meta.color });
                }
            }
        }
    } catch (_e) {
        // fail silent
    }
    renderChips();
}

function escapeText(s) {
    return String(s).replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" }[c]));
}

function escapeAttr(s) {
    return String(s).replace(/["'<>&]/g, (c) => ({
        '"': "&quot;", "'": "&#39;", "<": "&lt;", ">": "&gt;", "&": "&amp;",
    }[c]));
}

// Auto-init: when this module is imported on a page with an `.editor-layout`
// carrying a real node id, wire the chip input into `#editor-metadata`.
// When the node id is absent (new-doc Create form), mount a staging variant
// instead — same UI, no HTTP; the selected tag names live on the host's
// `dataset.stagedTags` (comma-joined) until the create handler applies them.
// Pages that want manual control can skip the import and call `initTagChip`
// themselves.
export function autoInitEditorTagChip() {
    const layout = document.querySelector(".editor-layout");
    const host = document.getElementById("editor-metadata");
    if (!layout || !host) return;
    const nodeId = layout.dataset.nodeId;
    if (!nodeId || nodeId === "00000000-0000-0000-0000-000000000000") {
        initTagChipStaging(host);
        return;
    }
    initTagChip(host, nodeId);
}

/// Pre-create staging variant: same chip/popover UI, no HTTP.
/// Tag names accumulate in `host.dataset.stagedTags` (comma-joined) so the
/// new-doc Create handler can read them, POST the doc, then apply tags via
/// `/tags/for/:node_id` using the returned node id.
export async function initTagChipStaging(host) {
    if (!host) return;

    host.hidden = false;
    host.innerHTML = `
        <div class="tag-chip-input">
            <div class="tag-chip-input__chips" data-role="chips"></div>
            <div class="tag-chip-input__trigger-wrap">
                <button type="button"
                        class="tag-chip-input__trigger"
                        aria-haspopup="listbox"
                        aria-expanded="false"
                        data-role="trigger">
                    <span class="tag-chip-input__trigger-icon" aria-hidden="true">+</span>
                    <span class="tag-chip-input__trigger-label">Add tag</span>
                </button>
                <div class="tag-chip-input__popover" data-role="popover" hidden>
                    <div class="tag-chip-input__search">
                        <input type="text"
                               class="tag-chip-input__text"
                               placeholder="Filter tags…"
                               autocomplete="off"
                               spellcheck="false"
                               data-role="input" />
                    </div>
                    <div class="tag-chip-input__options" data-role="options" role="listbox"></div>
                    <div class="tag-chip-input__empty-hint" data-role="empty-hint" hidden>
                        No matching tags. <a href="/settings/tags">Create one</a>.
                    </div>
                </div>
            </div>
        </div>
    `;

    const chips = host.querySelector('[data-role="chips"]');
    const trigger = host.querySelector('[data-role="trigger"]');
    const popover = host.querySelector('[data-role="popover"]');
    const input = host.querySelector('[data-role="input"]');
    const options = host.querySelector('[data-role="options"]');
    const emptyHint = host.querySelector('[data-role="empty-hint"]');

    const current = new Map();
    let allTags = [];
    let activeIndex = -1;
    let searchTimer = null;

    function syncDataset() {
        host.dataset.stagedTags = [...current.keys()].join(",");
    }

    function renderChips() {
        chips.innerHTML = "";
        if (current.size === 0) {
            const empty = document.createElement("span");
            empty.className = "tag-chip-input__empty";
            empty.textContent = "No tags applied.";
            chips.appendChild(empty);
            return;
        }
        for (const [name, meta] of current) {
            const el = document.createElement("span");
            el.className = "tag-chip tag-chip--removable";
            el.innerHTML = `
                <span class="tag-chip__dot" style="background: ${escapeAttr(meta.color || '#64748b')}"></span>
                <span class="tag-chip__name">${escapeText(name)}</span>
                <button type="button" class="tag-chip__remove" aria-label="Remove ${escapeAttr(name)}">&times;</button>
            `;
            el.querySelector(".tag-chip__remove").addEventListener("click", () => {
                current.delete(name);
                renderChips();
                syncDataset();
                renderOptions();
            });
            chips.appendChild(el);
        }
    }

    function filteredOptions() {
        const q = input.value.trim().toLowerCase();
        if (!q) return allTags;
        return allTags.filter((t) => t.name.toLowerCase().includes(q));
    }

    function renderOptions() {
        options.innerHTML = "";
        const list = filteredOptions();
        if (list.length === 0) {
            emptyHint.hidden = false;
            activeIndex = -1;
            return;
        }
        emptyHint.hidden = true;
        list.forEach((t, i) => {
            const applied = current.has(t.name);
            const row = document.createElement("button");
            row.type = "button";
            row.className = "tag-chip-input__option";
            row.setAttribute("role", "option");
            row.setAttribute("aria-selected", applied ? "true" : "false");
            row.dataset.name = t.name;
            row.dataset.color = t.color;
            row.dataset.index = String(i);
            row.innerHTML = `
                <span class="tag-chip__dot" style="background: ${escapeAttr(t.color)}"></span>
                <span class="tag-chip-input__option-name">${escapeText(t.name)}</span>
                ${t.description ? `<span class="tag-chip-input__option-desc">${escapeText(t.description)}</span>` : ""}
                <span class="tag-chip-input__check" aria-hidden="true">${applied ? "✓" : ""}</span>
            `;
            row.addEventListener("mousedown", (e) => {
                e.preventDefault();
                if (current.has(t.name)) {
                    current.delete(t.name);
                } else {
                    current.set(t.name, { name: t.name, color: t.color });
                }
                renderChips();
                syncDataset();
                renderOptions();
            });
            options.appendChild(row);
        });
        if (activeIndex < 0 || activeIndex >= list.length) activeIndex = 0;
        updateActiveOption();
    }

    function updateActiveOption() {
        const items = options.querySelectorAll(".tag-chip-input__option");
        items.forEach((el, i) => {
            el.classList.toggle("tag-chip-input__option--active", i === activeIndex);
            if (i === activeIndex) el.scrollIntoView({ block: "nearest" });
        });
    }

    function openPopover() {
        if (!popover.hidden) return;
        popover.hidden = false;
        trigger.setAttribute("aria-expanded", "true");
        input.value = "";
        renderOptions();
        setTimeout(() => input.focus({ preventScroll: true }), 0);
        document.addEventListener("mousedown", outsideClick, true);
        document.addEventListener("keydown", escapeKey, true);
    }

    function closePopover() {
        if (popover.hidden) return;
        popover.hidden = true;
        trigger.setAttribute("aria-expanded", "false");
        activeIndex = -1;
        document.removeEventListener("mousedown", outsideClick, true);
        document.removeEventListener("keydown", escapeKey, true);
    }

    function outsideClick(e) {
        if (!host.contains(e.target)) closePopover();
    }

    function escapeKey(e) {
        if (e.key === "Escape") {
            e.stopPropagation();
            closePopover();
            trigger.focus();
        }
    }

    trigger.addEventListener("click", (e) => {
        e.preventDefault();
        if (popover.hidden) openPopover(); else closePopover();
    });

    input.addEventListener("input", () => {
        clearTimeout(searchTimer);
        searchTimer = setTimeout(() => {
            activeIndex = 0;
            renderOptions();
        }, SEARCH_DEBOUNCE_MS);
    });

    input.addEventListener("keydown", (e) => {
        const items = options.querySelectorAll(".tag-chip-input__option");
        if (e.key === "ArrowDown") {
            e.preventDefault();
            if (items.length === 0) return;
            activeIndex = (activeIndex + 1) % items.length;
            updateActiveOption();
        } else if (e.key === "ArrowUp") {
            e.preventDefault();
            if (items.length === 0) return;
            activeIndex = (activeIndex - 1 + items.length) % items.length;
            updateActiveOption();
        } else if (e.key === "Enter") {
            if (activeIndex >= 0 && items[activeIndex]) {
                e.preventDefault();
                const el = items[activeIndex];
                if (current.has(el.dataset.name)) {
                    current.delete(el.dataset.name);
                } else {
                    current.set(el.dataset.name, { name: el.dataset.name, color: el.dataset.color });
                }
                renderChips();
                syncDataset();
                renderOptions();
            }
        }
    });

    try {
        const res = await fetch(`/tags/search?q=&limit=500`, { credentials: "same-origin" });
        if (res.ok) {
            const json = await res.json();
            if (Array.isArray(json)) allTags = json;
        }
    } catch (_e) {
        allTags = [];
    }
    syncDataset();
    renderChips();
}

if (typeof document !== "undefined") {
    if (document.readyState === "loading") {
        document.addEventListener("DOMContentLoaded", autoInitEditorTagChip, { once: true });
    } else {
        autoInitEditorTagChip();
    }
}
