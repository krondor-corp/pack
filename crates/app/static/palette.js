(function () {
    "use strict";

    const DEBOUNCE_MS = 150;
    const ENDPOINT = "/palette";

    let overlay = null;
    let input = null;
    let list = null;
    let empty = null;
    let hint = null;
    let results = { filter: null, documents: [], tags: [] };
    let flat = []; // flattened rows for keyboard nav
    let selectedIndex = 0;
    let debounceTimer = null;
    let lastQuery = "";
    let previousFocus = null;

    function build() {
        overlay = document.createElement("div");
        overlay.id = "palette";
        overlay.className = "palette palette--hidden";
        overlay.setAttribute("role", "dialog");
        overlay.setAttribute("aria-modal", "true");
        overlay.setAttribute("aria-label", "Command palette");
        overlay.innerHTML = `
            <div class="palette__backdrop"></div>
            <div class="palette__modal" role="document">
                <div class="palette__input-row">
                    <span class="palette__prompt">⌘K</span>
                    <input type="text" class="palette__input"
                           placeholder="Search… (#tag to filter)"
                           autocomplete="off" spellcheck="false" />
                </div>
                <div class="palette__results" role="listbox"></div>
                <div class="palette__empty" hidden>No results.</div>
                <div class="palette__hint">
                    <span><kbd>↑</kbd><kbd>↓</kbd> navigate</span>
                    <span><kbd>↵</kbd> filter / open</span>
                    <span><kbd>esc</kbd> close</span>
                </div>
            </div>
        `;
        document.body.appendChild(overlay);
        input = overlay.querySelector(".palette__input");
        list = overlay.querySelector(".palette__results");
        empty = overlay.querySelector(".palette__empty");
        hint = overlay.querySelector(".palette__hint");

        overlay.querySelector(".palette__backdrop").addEventListener("click", close);
        input.addEventListener("input", onInput);
        input.addEventListener("keydown", onKeyDown);
    }

    function open() {
        if (!overlay) build();
        previousFocus = document.activeElement;
        overlay.classList.remove("palette--hidden");
        input.value = "";
        lastQuery = "";
        results = { documents: [], tags: [] };
        flat = [];
        selectedIndex = 0;
        render();
        setTimeout(() => input.focus(), 0);
    }

    function close() {
        if (!overlay) return;
        overlay.classList.add("palette--hidden");
        if (previousFocus && typeof previousFocus.focus === "function") {
            previousFocus.focus();
        }
    }

    function isOpen() {
        return overlay && !overlay.classList.contains("palette--hidden");
    }

    function onInput() {
        const q = input.value;
        if (debounceTimer) clearTimeout(debounceTimer);
        if (!q.trim()) {
            results = { filter: null, documents: [], tags: [] };
            flat = [];
            selectedIndex = 0;
            render();
            return;
        }
        debounceTimer = setTimeout(() => fetchResults(q), DEBOUNCE_MS);
    }

    async function fetchResults(q) {
        if (q === lastQuery) return;
        lastQuery = q;
        try {
            const res = await fetch(ENDPOINT + "?q=" + encodeURIComponent(q), {
                headers: { Accept: "application/json" },
            });
            if (!res.ok) throw new Error("palette fetch failed");
            const data = await res.json();
            if (input.value !== q) return; // stale
            results = data;
            flattenResults();
            selectedIndex = 0;
            render();
        } catch (err) {
            console.error("palette:", err);
        }
    }

    function flattenResults() {
        flat = [];
        // The commit action first: Enter with nothing arrowed applies the
        // search as a persistent filter on the files view.
        if (results.filter) flat.push({ kind: "filter", item: results.filter });
        (results.documents || []).forEach((d) => flat.push({ kind: "document", item: d }));
        (results.tags || []).forEach((t) => flat.push({ kind: "tag", item: t }));
    }

    function render() {
        list.innerHTML = "";
        const hasAny = flat.length > 0;
        empty.hidden = hasAny || !input.value.trim();
        list.hidden = !hasAny;

        let flatIndex = 0;

        const sections = [
            { key: "filter", label: "", items: results.filter ? [results.filter] : [] },
            { key: "document", label: "Documents", items: results.documents || [] },
            { key: "tag", label: "Tags", items: results.tags || [] },
        ];

        for (const section of sections) {
            if (!section.items.length) continue;
            if (section.label) {
                const header = document.createElement("div");
                header.className = "palette__section";
                header.textContent = section.label;
                list.appendChild(header);
            }
            for (const item of section.items) {
                const row = renderRow(section.key, item, flatIndex);
                list.appendChild(row);
                flatIndex += 1;
            }
        }
    }

    function renderRow(kind, item, idx) {
        const row = document.createElement("button");
        row.type = "button";
        row.className = kind === "filter" ? "palette__row palette__row--filter" : "palette__row";
        row.setAttribute("role", "option");
        row.dataset.index = String(idx);
        if (idx === selectedIndex) row.classList.add("palette__row--active");

        const icon = document.createElement("span");
        icon.className = "palette__icon";
        icon.innerHTML = iconFor(kind, item);

        const body = document.createElement("span");
        body.className = "palette__body";

        const title = document.createElement("span");
        title.className = "palette__title";
        title.textContent = titleFor(kind, item);

        const meta = document.createElement("span");
        meta.className = "palette__meta";
        meta.textContent = metaFor(kind, item);

        body.appendChild(title);
        if (meta.textContent) body.appendChild(meta);

        row.appendChild(icon);
        row.appendChild(body);

        row.addEventListener("mouseenter", () => {
            selectedIndex = idx;
            highlight();
        });
        row.addEventListener("click", () => navigateTo(idx));
        return row;
    }

    function iconFor(kind, item) {
        if (kind === "filter") return `<uk-icon icon="filter" ratio="0.8"></uk-icon>`;
        if (kind === "document") return `<uk-icon icon="file-text" ratio="0.8"></uk-icon>`;
        if (kind === "tag") {
            const color = (item.color || "#888").replace(/"/g, "");
            return `<span class="palette__tag-dot" style="background:${color}"></span>`;
        }
        return "";
    }

    function titleFor(kind, item) {
        if (kind === "filter") {
            const parts = [];
            if (item.q) parts.push('“' + item.q + '”');
            (item.tags || []).forEach((t) => parts.push("#" + t.name));
            return "Filter files: " + parts.join("  ");
        }
        if (kind === "document") {
            const segs = item.path.split("/").filter(Boolean);
            return segs[segs.length - 1] || item.path;
        }
        if (kind === "tag") return "#" + item.name;
        return "";
    }

    function metaFor(kind, item) {
        if (kind === "filter") return "show only matching documents in the tree";
        if (kind === "document") {
            return item.heading && item.heading.length ? item.heading : item.path;
        }
        return "";
    }

    function highlight() {
        const rows = list.querySelectorAll(".palette__row");
        rows.forEach((r) => {
            const idx = parseInt(r.dataset.index, 10);
            r.classList.toggle("palette__row--active", idx === selectedIndex);
            if (idx === selectedIndex) {
                r.scrollIntoView({ block: "nearest" });
            }
        });
    }

    function navigateTo(idx) {
        const entry = flat[idx];
        if (!entry) return;
        if (entry.kind === "tag") {
            // Complete the trailing #partial and keep composing.
            const completed = input.value.replace(/#[^\s#]*$/, "") + "#" + entry.item.name + " ";
            input.value = completed;
            input.focus();
            onInput();
            return;
        }
        const url = entry.item.url;
        close();
        if (!url) return;
        // On the workspace page the app opens its own URLs without a reload.
        if (window.__packNavigate && window.__packNavigate(url)) return;
        window.location.href = url;
    }

    function onKeyDown(e) {
        if (e.key === "Escape") {
            e.preventDefault();
            close();
        } else if (e.key === "ArrowDown") {
            e.preventDefault();
            if (flat.length) {
                selectedIndex = (selectedIndex + 1) % flat.length;
                highlight();
            }
        } else if (e.key === "ArrowUp") {
            e.preventDefault();
            if (flat.length) {
                selectedIndex = (selectedIndex - 1 + flat.length) % flat.length;
                highlight();
            }
        } else if (e.key === "Enter") {
            e.preventDefault();
            if (flat.length) navigateTo(selectedIndex);
        }
    }

    window.packKeys.register("mod+k", "Open the command palette", () => {
        if (isOpen()) close();
        else open();
    }, { inInputs: true });
    // The header's ⌘K button (static chrome, survives htmx swaps).
    document.addEventListener("click", (e) => {
        if (e.target.closest && e.target.closest("#palette-open")) open();
    });
})();
