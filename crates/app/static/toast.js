(function () {
    "use strict";

    const MAX_VISIBLE = 4;
    const AUTO_DISMISS_MS = 5000;

    let container = null;

    function ensureContainer() {
        if (container) return container;
        container = document.createElement("div");
        container.id = "toast-container";
        container.className = "toast-container";
        container.setAttribute("role", "region");
        container.setAttribute("aria-label", "Notifications");
        document.body.appendChild(container);
        return container;
    }

    function trimOverflow() {
        const list = container.querySelectorAll(".toast");
        for (let i = 0; i < list.length - MAX_VISIBLE; i++) {
            dismiss(list[i]);
        }
    }

    function dismiss(el) {
        if (!el || el.dataset.dismissing === "1") return;
        el.dataset.dismissing = "1";
        el.classList.add("toast--leaving");
        setTimeout(() => el.remove(), 180);
    }

    function normalizeLevel(level) {
        const l = String(level || "info").toLowerCase();
        if (["error", "warn", "info", "success"].includes(l)) return l;
        if (l === "warning") return "warn";
        return "info";
    }

    function show(level, title, body) {
        ensureContainer();
        const lv = normalizeLevel(level);
        const el = document.createElement("div");
        el.className = `toast toast--${lv}`;
        el.setAttribute("role", lv === "error" || lv === "warn" ? "alert" : "status");

        const head = document.createElement("div");
        head.className = "toast__head";
        const titleEl = document.createElement("span");
        titleEl.className = "toast__title";
        titleEl.textContent = title || defaultTitle(lv);
        head.appendChild(titleEl);

        const close = document.createElement("button");
        close.type = "button";
        close.className = "toast__close";
        close.setAttribute("aria-label", "Dismiss notification");
        close.textContent = "×";
        close.addEventListener("click", () => dismiss(el));
        head.appendChild(close);

        el.appendChild(head);

        if (body) {
            const bodyEl = document.createElement("div");
            bodyEl.className = "toast__body";
            bodyEl.textContent = body;
            el.appendChild(bodyEl);
        }

        container.appendChild(el);
        trimOverflow();

        if (lv === "info" || lv === "success") {
            setTimeout(() => dismiss(el), AUTO_DISMISS_MS);
        }
        return el;
    }

    function defaultTitle(level) {
        switch (level) {
            case "error":
                return "Something went wrong";
            case "warn":
                return "Heads up";
            case "success":
                return "Done";
            default:
                return "Notice";
        }
    }

    // Public API
    window.toast = function (level, title, body) {
        return show(level, title, body);
    };

    // HTMX HX-Trigger auto-dispatches `toast` event on body with detail payload.
    // Server sets: HX-Trigger: {"toast": {"level": "error", "title": "...", "body": "..."}}
    function handleToastEvent(e) {
        const d = e.detail || {};
        const level = d.level || (d.kind === "err" ? "error" : "info");
        show(level, d.title, d.body);
    }
    document.body.addEventListener("toast", handleToastEvent);
    // Also accept a namespaced variant for callers avoiding name collisions
    document.body.addEventListener("pack:toast", handleToastEvent);

    // HTMX response-error catch-all — toast a generic error for any failed request
    // (skips 4xx that the page handles with a user-facing swap).
    document.body.addEventListener("htmx:responseError", function (e) {
        const x = e.detail && e.detail.xhr;
        if (!x) return;
        // If the response included an HX-Trigger toast, skip — handled above.
        if (x.getResponseHeader && x.getResponseHeader("HX-Trigger")) return;
        show(
            "error",
            "Request failed",
            `${x.status || ""} ${x.statusText || ""}`.trim() || "The server returned an error."
        );
    });

    document.body.addEventListener("htmx:sendError", function () {
        show("error", "Network error", "Could not reach the server.");
    });
})();
