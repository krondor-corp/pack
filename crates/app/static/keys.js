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

    window.packKeys = { register, bindings };
})();
