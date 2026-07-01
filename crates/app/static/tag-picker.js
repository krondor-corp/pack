// Reusable tag-filter picker. Mounts on any `[data-tag-picker]` element and
// drives an htmx navigation to `<data-base>?tags=a,b` as tags are toggled.
// Renders selected chips + an autocomplete popover fed by `/tags/search`.
// Mirrors the search page's picker, but generalized via data attributes so it
// works for the file tree, search, or anywhere else.
(function () {
    "use strict";

    let TAG_CACHE = null; // shared across pickers; [{name,color,description}]

    async function loadTags() {
        if (TAG_CACHE) return TAG_CACHE;
        try {
            const res = await fetch("/tags/search?q=&limit=500", {
                credentials: "same-origin",
            });
            if (res.ok) {
                const json = await res.json();
                if (Array.isArray(json)) TAG_CACHE = json;
            }
        } catch (_) {}
        return TAG_CACHE || [];
    }

    function escapeText(s) {
        const d = document.createElement("div");
        d.textContent = s || "";
        return d.innerHTML;
    }
    function escapeAttr(s) {
        return escapeText(s).replace(/"/g, "&quot;");
    }

    function colorOf(tags, name) {
        const t = tags.find((x) => x.name === name);
        return (t && t.color) || "#64748b";
    }

    function bind(picker) {
        if (picker.dataset.bound === "1") return;
        picker.dataset.bound = "1";

        const base = picker.dataset.base || "/files";
        const chips = picker.querySelector('[data-role="chips"]');
        const trigger = picker.querySelector('[data-role="trigger"]');
        const popover = picker.querySelector('[data-role="popover"]');
        const input = picker.querySelector('[data-role="input"]');
        const options = picker.querySelector('[data-role="options"]');
        const emptyHint = picker.querySelector('[data-role="empty-hint"]');

        const selected = new Set(
            (picker.dataset.selected || "")
                .split(",")
                .map((s) => s.trim())
                .filter(Boolean)
        );
        let allTags = [];

        function toggleUrl(name) {
            const next = new Set(selected);
            next.has(name) ? next.delete(name) : next.add(name);
            const params = new URLSearchParams();
            if (next.size) params.set("tags", [...next].join(","));
            const qs = params.toString();
            return qs ? base + "?" + qs : base;
        }

        function nav(url) {
            if (window.htmx) {
                window.htmx.ajax("GET", url, {
                    target: "#main-content",
                    swap: "innerHTML",
                });
                window.history.pushState({}, "", url);
            } else {
                window.location.href = url;
            }
        }

        function renderChips() {
            chips.innerHTML = "";
            for (const name of selected) {
                const chip = document.createElement("button");
                chip.type = "button";
                chip.className = "tag-chip tag-chip--removable";
                chip.title = "Remove filter";
                chip.innerHTML =
                    `<span class="tag-chip__dot" style="background: ${escapeAttr(colorOf(allTags, name))}"></span>` +
                    `<span class="tag-chip__name">${escapeText(name)}</span>` +
                    `<span class="tag-chip__remove" aria-label="Remove">&times;</span>`;
                chip.addEventListener("click", () => nav(toggleUrl(name)));
                chips.appendChild(chip);
            }
        }

        function filtered() {
            const q = input.value.trim().toLowerCase();
            return q
                ? allTags.filter((t) => t.name.toLowerCase().includes(q))
                : allTags;
        }

        function renderOptions() {
            options.innerHTML = "";
            const list = filtered();
            emptyHint.hidden = list.length > 0;
            for (const t of list) {
                const applied = selected.has(t.name);
                const row = document.createElement("button");
                row.type = "button";
                row.className = "tag-chip-input__option";
                row.setAttribute("role", "option");
                row.setAttribute("aria-selected", applied ? "true" : "false");
                row.innerHTML =
                    `<span class="tag-chip__dot" style="background: ${escapeAttr(t.color || "#64748b")}"></span>` +
                    `<span class="tag-chip-input__option-name">${escapeText(t.name)}</span>` +
                    (t.description
                        ? `<span class="tag-chip-input__option-desc">${escapeText(t.description)}</span>`
                        : "<span></span>") +
                    `<span class="tag-chip-input__check" aria-hidden="true">${applied ? "✓" : ""}</span>`;
                row.addEventListener("click", () => nav(toggleUrl(t.name)));
                options.appendChild(row);
            }
        }

        function open() {
            if (!popover.hidden) return;
            popover.hidden = false;
            trigger.setAttribute("aria-expanded", "true");
            input.value = "";
            renderOptions();
            setTimeout(() => input.focus({ preventScroll: true }), 0);
            document.addEventListener("mousedown", outside, true);
            document.addEventListener("keydown", esc, true);
        }
        function close() {
            if (popover.hidden) return;
            popover.hidden = true;
            trigger.setAttribute("aria-expanded", "false");
            document.removeEventListener("mousedown", outside, true);
            document.removeEventListener("keydown", esc, true);
        }
        function outside(e) {
            if (!picker.contains(e.target)) close();
        }
        function esc(e) {
            if (e.key === "Escape") {
                e.stopPropagation();
                close();
                trigger.focus();
            }
        }

        trigger.addEventListener("click", () => (popover.hidden ? open() : close()));
        input.addEventListener("input", renderOptions);

        loadTags().then((tags) => {
            allTags = tags;
            renderChips();
            if (!popover.hidden) renderOptions();
        });
        renderChips();
    }

    function mountAll() {
        document.querySelectorAll("[data-tag-picker]").forEach(bind);
    }

    document.addEventListener("DOMContentLoaded", mountAll);
    document.body.addEventListener("htmx:afterSettle", mountAll);
})();
