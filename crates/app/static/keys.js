/* Keybinding registry — THE way to add a shortcut.
 *
 * One capture-phase listener; handlers register declaratively:
 *
 *     window.packKeys.register("mod+b", "Toggle file tree", () => { … });
 *
 * Combo grammar: "mod+shift+k" — `mod` is ⌘ on mac, ctrl elsewhere; order
 * of modifiers doesn't matter; the key is `event.key` lowercased.
 * Re-registering a combo overwrites (htmx swaps re-init page modules, so
 * overwrite-on-register is what makes rebinding safe).
 *
 * Handlers are suppressed while typing (inputs, textareas, contenteditable)
 * unless registered with { inInputs: true }.
 *
 * `window.packKeys.bindings` is inspectable — a future help overlay can
 * enumerate combos + descriptions for free.
 */
(function () {
    "use strict";

    const bindings = new Map();

    function normalize(combo) {
        const parts = combo.toLowerCase().split("+");
        const key = parts.pop();
        const mods = new Set(parts);
        return (
            (mods.has("mod") ? "mod+" : "") +
            (mods.has("shift") ? "shift+" : "") +
            (mods.has("alt") ? "alt+" : "") +
            key
        );
    }

    function comboOf(e) {
        return (
            (e.metaKey || e.ctrlKey ? "mod+" : "") +
            (e.shiftKey ? "shift+" : "") +
            (e.altKey ? "alt+" : "") +
            (e.key || "").toLowerCase()
        );
    }

    function isTyping(el) {
        if (!el) return false;
        const tag = (el.tagName || "").toLowerCase();
        if (tag === "input" || tag === "textarea" || tag === "select") return true;
        return !!(el.closest && el.closest("[contenteditable=''], [contenteditable='true']"));
    }

    function register(combo, description, handler, opts) {
        bindings.set(normalize(combo), {
            description,
            handler,
            opts: opts || {},
        });
    }

    document.addEventListener(
        "keydown",
        (e) => {
            const b = bindings.get(comboOf(e));
            if (!b) return;
            if (!b.opts.inInputs && isTyping(e.target)) return;
            e.preventDefault();
            b.handler(e);
        },
        true
    );

    // ── Help overlay: enumerates the registry, so it's always current. ──
    const IS_MAC = /mac/i.test(navigator.platform || "");
    function pretty(combo) {
        return combo
            .split("+")
            .map((part) => {
                if (part === "mod") return IS_MAC ? "\u2318" : "Ctrl";
                if (part === "shift") return IS_MAC ? "\u21e7" : "Shift";
                if (part === "alt") return IS_MAC ? "\u2325" : "Alt";
                return part.length === 1 ? part.toUpperCase() : part;
            })
            .join(IS_MAC ? "" : "+");
    }

    let helpOverlay = null;
    function closeHelp() {
        if (helpOverlay) { helpOverlay.remove(); helpOverlay = null; }
    }
    function showHelp() {
        closeHelp();
        helpOverlay = document.createElement("div");
        helpOverlay.className = "keys-help";
        const rows = [...bindings.entries()]
            .map(([combo, b]) =>
                `<div class="keys-help__row">
                    <kbd class="keys-help__kbd">${pretty(combo)}</kbd>
                    <span class="keys-help__desc">${b.description}</span>
                </div>`)
            .join("");
        helpOverlay.innerHTML = `
            <div class="keys-help__backdrop"></div>
            <div class="keys-help__modal" role="dialog" aria-label="Keyboard shortcuts">
                <div class="keys-help__title">Keyboard shortcuts</div>
                ${rows}
            </div>`;
        helpOverlay.querySelector(".keys-help__backdrop").addEventListener("click", closeHelp);
        document.body.appendChild(helpOverlay);
    }

    document.addEventListener("keydown", (e) => {
        if (e.key === "Escape" && helpOverlay) { e.preventDefault(); closeHelp(); }
    }, true);
    document.addEventListener("click", (e) => {
        if (e.target.closest && e.target.closest("#keys-help")) showHelp();
    });
    register("shift+?", "Show keyboard shortcuts", showHelp);

    window.packKeys = { register, bindings, showHelp };
})();
