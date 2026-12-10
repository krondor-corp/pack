export function initTree() {
    const list = document.getElementById("tree-list");
    if (!list) return;

    initCollapse(list);
    initTagPopover(list);
    initContextMenu(list);
    initTreeKeys(list);

    const dialog = document.getElementById("new-folder-dialog");
    const dialogInput = document.getElementById("new-folder-input");
    const dialogError = document.getElementById("new-folder-error");
    const dialogSubmit = document.getElementById("new-folder-submit");
    const dialogCancel = document.getElementById("new-folder-cancel");

    function showError(msg) {
        if (!dialogError) return;
        dialogError.textContent = msg;
        dialogError.hidden = false;
    }

    function clearError() {
        if (!dialogError) return;
        dialogError.textContent = "";
        dialogError.hidden = true;
    }

    async function submitNewFolder() {
        const raw = (dialogInput?.value || "").trim();
        if (!raw) { showError("Name is required"); return; }
        const path = raw.startsWith("/") ? raw : `/${raw}`;

        dialogSubmit.disabled = true;
        try {
            const res = await fetch("/files/mkdir", {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ path }),
            });
            const json = await res.json();
            if (res.ok && json.ok) {
                window.location.reload();
            } else {
                showError(json.error || "mkdir failed");
                dialogSubmit.disabled = false;
            }
        } catch {
            showError("mkdir failed");
            dialogSubmit.disabled = false;
        }
    }

    if (dialog) {
        dialogCancel?.addEventListener("click", () => dialog.close());

        dialogSubmit?.addEventListener("click", submitNewFolder);

        dialogInput?.addEventListener("keydown", (e) => {
            if (e.key === "Enter") { e.preventDefault(); submitNewFolder(); }
        });

        dialogInput?.addEventListener("input", clearError);
    }

    const newFileTriggers = document.querySelectorAll('[data-action="new-file"]');
    const fileDialog = document.getElementById("new-file-dialog");
    const filePathInput = document.getElementById("new-file-path");
    const fileError = document.getElementById("new-file-error");
    const fileSubmit = document.getElementById("new-file-submit");
    const fileCancel = document.getElementById("new-file-cancel");

    function showFileError(msg) {
        if (!fileError) return;
        fileError.textContent = msg;
        fileError.hidden = false;
    }

    function clearFileError() {
        if (!fileError) return;
        fileError.textContent = "";
        fileError.hidden = true;
    }

    async function submitNewFile() {
        const raw = (filePathInput?.value || "").trim();
        if (!raw) { showFileError("Path is required"); return; }
        const path = raw.startsWith("/") ? raw : `/${raw}`;
        if (path.endsWith("/")) { showFileError("Path must name a document"); return; }

        fileSubmit.disabled = true;
        try {
            const body = new URLSearchParams();
            body.set("path", path);
            body.set("content", "");
            const res = await fetch("/files/new", {
                method: "POST",
                headers: { "Content-Type": "application/x-www-form-urlencoded" },
                body: body.toString(),
                redirect: "manual",
            });
            // create.rs redirects unconditionally; treat any non-error as success
            // and navigate to the editor for the new file.
            if (res.status < 400 || res.type === "opaqueredirect") {
                window.location.href = `/files/edit${path}`;
            } else {
                showFileError("Create failed");
                fileSubmit.disabled = false;
            }
        } catch {
            showFileError("Create failed");
            fileSubmit.disabled = false;
        }
    }

    // Openers are shared with the context menus, which prefill the path.
    function openFileDialog(prefill) {
        if (!fileDialog) return;
        clearFileError();
        if (filePathInput) filePathInput.value = prefill || "/";
        fileSubmit.disabled = false;
        fileDialog.showModal();
        filePathInput?.focus();
        // Caret at the end so typing continues the prefilled prefix.
        if (filePathInput) {
            const n = filePathInput.value.length;
            filePathInput.setSelectionRange(n, n);
        }
    }
    function openFolderDialog(prefill) {
        if (!dialog) return;
        clearError();
        dialogInput.value = prefill || "/";
        dialogSubmit.disabled = false;
        dialog.showModal();
        dialogInput.focus();
        const n = dialogInput.value.length;
        dialogInput.setSelectionRange(n, n);
    }
    window.__packOpenFileDialog = openFileDialog;
    window.__packOpenFolderDialog = openFolderDialog;

    if (newFileTriggers.length && fileDialog) {
        newFileTriggers.forEach(el => el.addEventListener("click", () => openFileDialog("/")));

        fileCancel?.addEventListener("click", () => fileDialog.close());
        fileSubmit?.addEventListener("click", submitNewFile);
        filePathInput?.addEventListener("keydown", (e) => {
            if (e.key === "Enter") { e.preventDefault(); submitNewFile(); }
        });
        filePathInput?.addEventListener("input", clearFileError);
    }

    function nameOf(path) {
        const i = path.lastIndexOf("/");
        return i === -1 ? path : path.slice(i + 1);
    }

    function joinPath(parent, name) {
        if (parent === "/" || parent === "") return `/${name}`;
        return `${parent}/${name}`;
    }

    async function moveTo(src, dstParent) {
        const dst = joinPath(dstParent, nameOf(src));
        if (dst === src) return;
        if (dst.startsWith(`${src}/`)) return;

        try {
            const srcEncoded = src.startsWith("/") ? src.slice(1) : src;
            const res = await fetch(`/files/mv/${srcEncoded}`, {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ dst }),
            });
            const json = await res.json();
            if (res.ok && json.ok) {
                window.location.reload();
            } else {
                alert(json.error || "move failed");
            }
        } catch {
            alert("move failed");
        }
    }

    let draggedPath = null;

    list.addEventListener("dragstart", (e) => {
        const item = e.target.closest(".tree-item[data-path]");
        if (!item) return;
        draggedPath = item.dataset.path;
        e.dataTransfer.effectAllowed = "move";
        e.dataTransfer.setData("text/plain", draggedPath);
        item.classList.add("tree-item--dragging");
    });

    list.addEventListener("dragend", (e) => {
        const item = e.target.closest(".tree-item");
        if (item) item.classList.remove("tree-item--dragging");
        list.querySelectorAll(".tree-item--drop-target, .tree-pane__list--drop-target")
            .forEach(el => el.classList.remove("tree-item--drop-target", "tree-pane__list--drop-target"));
        draggedPath = null;
    });

    function clearDropTargets() {
        list.querySelectorAll(".tree-item--drop-target")
            .forEach(el => el.classList.remove("tree-item--drop-target"));
        list.classList.remove("tree-pane__list--drop-target");
    }

    list.addEventListener("dragover", (e) => {
        if (!draggedPath) return;
        const folder = e.target.closest('.tree-item[data-kind="folder"]');
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        clearDropTargets();
        if (folder && folder.dataset.path !== draggedPath) {
            folder.classList.add("tree-item--drop-target");
        } else {
            list.classList.add("tree-pane__list--drop-target");
        }
    });

    list.addEventListener("dragleave", (e) => {
        if (e.target === list) list.classList.remove("tree-pane__list--drop-target");
    });

    list.addEventListener("drop", (e) => {
        if (!draggedPath) return;
        e.preventDefault();
        const folder = e.target.closest('.tree-item[data-kind="folder"]');
        clearDropTargets();
        const dstParent = folder ? folder.dataset.path : "/";
        moveTo(draggedPath, dstParent);
    });
}

// ── Folder collapse ─────────────────────────────────────────────────────
// The chevron toggles a path in localStorage; the APPLICATION of that state
// lives in a synchronous inline script in tree_pane.html (so it runs before
// first paint — an async-imported applier here blipped on every swap).
const COLLAPSE_KEY = "tree-collapsed";

function initCollapse(list) {
    if (list.dataset.filtered === "true") return;

    list.addEventListener("click", (e) => {
        // The tag button opens the in-place editor, not a toggle.
        if (e.target.closest(".tree-item__tagbtn")) return;
        // Folder rows toggle collapse anywhere on the row (they no longer
        // navigate — folder tags are edited in place via the tag button).
        const row = e.target.closest('.tree-item[data-kind="folder"][data-path]');
        if (!row) return;
        e.preventDefault();
        e.stopPropagation();
        const path = row.dataset.path;
        let collapsed;
        try {
            collapsed = JSON.parse(localStorage.getItem(COLLAPSE_KEY) || "[]");
        } catch (_) { collapsed = []; }
        const idx = collapsed.indexOf(path);
        if (idx === -1) collapsed.push(path);
        else collapsed.splice(idx, 1);
        try {
            localStorage.setItem(COLLAPSE_KEY, JSON.stringify(collapsed));
        } catch (_) { /* private mode — toggle still applies below */ }
        if (window.__packApplyTreeCollapse) window.__packApplyTreeCollapse();
    }, true);
}

// ── Folder tag popover ──────────────────────────────────────────────────
// The SAME tag-editor island as the document editor, mounted on demand in a
// popover anchored to the folder row. No dedicated folder page.
let __openTagPopover = null;

function initTagPopover(list) {
    let popover = null;

    function closePopover() {
        if (!popover) return;
        const path = popover.dataset.forPath;
        popover.remove();
        popover = null;
        document.removeEventListener("mousedown", onOutside, true);
        refreshDots(path);
    }

    async function refreshDots(path) {
        // Reflect edits back onto the row without re-rendering the tree.
        try {
            const res = await fetch("/rpc", {
                method: "POST",
                credentials: "same-origin",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "get_tags", params: { path } }),
            });
            const body = await res.json();
            const tags = (body.result && body.result.tags) || [];
            const row = list.querySelector(`.tree-item[data-kind="folder"][data-path="${CSS.escape(path)}"]`);
            if (!row) return;
            row.dataset.tags = tags.join(",");
            const dots = row.querySelector(".tree-item__dots");
            if (dots) {
                // Colors come with the island's registry cache next render;
                // neutral dots here are refreshed on the next tree load.
                dots.innerHTML = tags
                    .map((t) => `<span class="tree-item__dot" title="${t}"></span>`)
                    .join("");
            }
        } catch (_) { /* dots refresh is cosmetic */ }
    }

    function onOutside(e) {
        if (popover && !e.target.closest(".tree-tag-popover")) closePopover();
    }

    __openTagPopover = (row) => {
        if (!row) return;
        if (popover && popover.dataset.forPath === row.dataset.path) {
            closePopover();
            return;
        }
        closePopover();

        popover = document.createElement("div");
        popover.className = "tree-tag-popover";
        popover.dataset.forPath = row.dataset.path;
        const island = document.createElement("div");
        island.setAttribute("data-island", "tag-editor");
        island.setAttribute("data-path", row.dataset.path);
        island.setAttribute("data-tags", row.dataset.tags || "");
        island.setAttribute("data-inherited", "");
        popover.appendChild(island);
        const hint = document.createElement("div");
        hint.className = "tree-tag-popover__hint";
        hint.textContent = "Inherited by everything inside this folder";
        popover.appendChild(hint);

        row.insertAdjacentElement("afterend", popover);
        if (window.__packMountIslands) window.__packMountIslands();
        document.addEventListener("mousedown", onOutside, true);
        const inp = popover.querySelector("input");
        if (inp) inp.focus();
    };
}


// ── Context menu ────────────────────────────────────────────────────────
// Right-click on a tree row: the one place for row-level actions. Replaces
// per-action hover buttons.
function initContextMenu(list) {
    let menu = null;

    function closeMenu() {
        if (menu) { menu.remove(); menu = null; }
        document.removeEventListener("mousedown", onOutside, true);
        document.removeEventListener("keydown", onEscape, true);
    }
    function onOutside(e) {
        if (menu && !e.target.closest(".ctx-menu")) closeMenu();
    }
    function onEscape(e) {
        if (e.key === "Escape") closeMenu();
    }

    function item(label, icon, onPick) {
        const el = document.createElement("button");
        el.type = "button";
        el.className = "ctx-menu__item";
        el.innerHTML = `<uk-icon icon="${icon}" ratio="0.7"></uk-icon><span>${label}</span>`;
        el.addEventListener("click", () => { closeMenu(); onPick(); });
        return el;
    }

    function refreshMain() {
        if (window.htmx) {
            window.htmx.ajax("GET", window.location.pathname + window.location.search, {
                target: "#main-content",
                swap: "innerHTML",
            });
        } else {
            window.location.reload();
        }
    }

    async function rpc(method, params) {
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

    async function doDelete(path, isFolder) {
        const what = isFolder ? `folder ${path} and everything inside it` : path;
        if (!window.confirm(`Delete ${what}?`)) return;
        try {
            await rpc("rm", { document: { path }, recursive: isFolder });
            if (!isFolder && window.location.pathname.startsWith("/files" + path)) {
                if (window.htmx) {
                    window.htmx.ajax("GET", "/files", { target: "#main-content", swap: "innerHTML" });
                    history.pushState({}, "", "/files");
                    return;
                }
            }
            refreshMain();
        } catch (e) {
            if (window.toast) window.toast("error", "Delete failed", String(e.message || e));
        }
    }

    function openRename(row) {
        const dialog = document.getElementById("rename-dialog");
        const input = document.getElementById("rename-input");
        const error = document.getElementById("rename-error");
        const submit = document.getElementById("rename-submit");
        const cancel = document.getElementById("rename-cancel");
        if (!dialog || !input || !submit) return;
        const src = row.dataset.path;
        const parent = src.slice(0, src.lastIndexOf("/")) || "";
        input.value = src.slice(src.lastIndexOf("/") + 1);
        error.hidden = true;
        submit.disabled = false;

        const doRename = async () => {
            const name = input.value.trim();
            if (!name) { error.textContent = "Name is required"; error.hidden = false; return; }
            if (name.includes("/")) { error.textContent = "Name cannot contain /"; error.hidden = false; return; }
            submit.disabled = true;
            try {
                const res = await fetch(`/files/mv/${encodeURIComponent(src.slice(1)).replace(/%2F/g, "/")}`, {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ dst: `${parent}/${name}` }),
                });
                const json = await res.json();
                if (res.ok && json.ok) { dialog.close(); refreshMain(); }
                else { error.textContent = json.error || "rename failed"; error.hidden = false; submit.disabled = false; }
            } catch (_) {
                error.textContent = "rename failed"; error.hidden = false; submit.disabled = false;
            }
        };
        submit.onclick = doRename;
        cancel.onclick = () => dialog.close();
        input.onkeydown = (e) => { if (e.key === "Enter") { e.preventDefault(); doRename(); } };
        dialog.showModal();
        input.select();
    }

    list.addEventListener("contextmenu", (e) => {
        const row = e.target.closest(".tree-item[data-path]");
        if (!row) {
            // Empty space below the rows: root-level creation.
            e.preventDefault();
            closeMenu();
            menu = document.createElement("div");
            menu.className = "ctx-menu";
            menu.appendChild(item("New file", "file-plus", () => {
                if (window.__packOpenFileDialog) window.__packOpenFileDialog("/");
            }));
            menu.appendChild(item("New folder", "folder-plus", () => {
                if (window.__packOpenFolderDialog) window.__packOpenFolderDialog("/");
            }));
            document.body.appendChild(menu);
            const mw0 = menu.offsetWidth, mh0 = menu.offsetHeight;
            menu.style.left = Math.min(e.clientX, window.innerWidth - mw0 - 8) + "px";
            menu.style.top = Math.min(e.clientY, window.innerHeight - mh0 - 8) + "px";
            document.addEventListener("mousedown", onOutside, true);
            document.addEventListener("keydown", onEscape, true);
            return;
        }
        e.preventDefault();
        closeMenu();

        const isFolder = row.dataset.kind === "folder";
        const path = row.dataset.path;

        menu = document.createElement("div");
        menu.className = "ctx-menu";
        if (isFolder) {
            menu.appendChild(item("Edit tags…", "tag", () => {
                if (__openTagPopover) __openTagPopover(row);
            }));
            menu.appendChild(item("New file inside", "file-plus", () => {
                if (window.__packOpenFileDialog) window.__packOpenFileDialog(path + "/");
            }));
            menu.appendChild(item("New folder inside", "folder-plus", () => {
                if (window.__packOpenFolderDialog) window.__packOpenFolderDialog(path + "/");
            }));
        }
        menu.appendChild(item("Rename…", "pencil", () => openRename(row)));
        menu.appendChild(item("Copy path", "clipboard", () => {
            if (navigator.clipboard) navigator.clipboard.writeText(path);
        }));
        menu.appendChild(item("Delete…", "trash-2", () => doDelete(path, isFolder)));

        document.body.appendChild(menu);
        // Position at the cursor, nudged inside the viewport.
        const mw = menu.offsetWidth, mh = menu.offsetHeight;
        menu.style.left = Math.min(e.clientX, window.innerWidth - mw - 8) + "px";
        menu.style.top = Math.min(e.clientY, window.innerHeight - mh - 8) + "px";

        document.addEventListener("mousedown", onOutside, true);
        document.addEventListener("keydown", onEscape, true);
    });
}

// ── Tree visibility + keyboard focus ────────────────────────────────────
function initTreeKeys(list) {
    const html = document.documentElement;

    function toggleTree() {
        const hidden = html.classList.toggle("tree-hidden");
        try {
            localStorage.setItem("tree-hidden", hidden ? "1" : "0");
        } catch (_) { /* non-persistent is fine */ }
    }

    // Header toggle (static chrome, survives swaps) — bind once globally.
    if (!window.__packTreeToggleBound) {
        window.__packTreeToggleBound = true;
        document.addEventListener("click", (e) => {
            if (e.target.closest && e.target.closest("#tree-toggle")) toggleTree();
        });
    }

    // On small screens the tree is an overlay: picking a file closes it.
    list.addEventListener("click", (e) => {
        if (!e.target.closest(".tree-item--file")) return;
        if (window.matchMedia("(max-width: 768px)").matches) {
            html.classList.add("tree-hidden");
            try { localStorage.setItem("tree-hidden", "1"); } catch (_) {}
        }
    });

    function visibleRows() {
        return [...list.querySelectorAll(".tree-item[data-path]")].filter((r) => !r.hidden);
    }

    function focusTree() {
        if (html.classList.contains("tree-hidden")) toggleTree();
        const rows = visibleRows();
        const target = list.querySelector(".tree-item--active") || rows[0];
        if (target) {
            target.setAttribute("tabindex", "-1");
            target.focus();
        }
    }

    window.packKeys.register("mod+b", "Show or hide the file tree", toggleTree, { inInputs: true });
    window.packKeys.register("mod+shift+e", "Focus the file tree", focusTree, { inInputs: true });

    // Roving arrow-key navigation while a row has focus.
    list.addEventListener("keydown", (e) => {
        const row = document.activeElement?.closest?.(".tree-item[data-path]");
        if (!row) return;
        const rows = visibleRows();
        const i = rows.indexOf(row);
        const move = (j) => {
            const next = rows[j];
            if (!next) return;
            next.setAttribute("tabindex", "-1");
            next.focus();
        };
        if (e.key === "ArrowDown") { e.preventDefault(); move(i + 1); }
        else if (e.key === "ArrowUp") { e.preventDefault(); move(i - 1); }
        else if (e.key === "Enter") {
            e.preventDefault();
            row.click();
        } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
            if (row.dataset.kind !== "folder") return;
            e.preventDefault();
            const collapsed = row.classList.contains("tree-item--collapsed");
            if ((e.key === "ArrowRight" && collapsed) || (e.key === "ArrowLeft" && !collapsed)) {
                row.click();
            }
        } else if (e.key === "Escape") {
            e.preventDefault();
            row.blur();
            document.querySelector(".editor-layout .ProseMirror")?.focus();
        }
    });
}
