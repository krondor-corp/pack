export function initTree() {
    const list = document.getElementById("tree-list");
    if (!list) return;

    initCollapse(list);

    const newFolderBtn = document.getElementById("new-folder-btn");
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

    if (newFolderBtn && dialog) {
        newFolderBtn.addEventListener("click", () => {
            clearError();
            dialogInput.value = "";
            dialogSubmit.disabled = false;
            dialog.showModal();
            dialogInput.focus();
        });

        dialogCancel?.addEventListener("click", () => dialog.close());

        dialogSubmit?.addEventListener("click", submitNewFolder);

        dialogInput?.addEventListener("keydown", (e) => {
            if (e.key === "Enter") { e.preventDefault(); submitNewFolder(); }
        });

        dialogInput?.addEventListener("input", clearError);
    }

    const newFileTriggers = document.querySelectorAll('[data-action="new-file"]');
    const fileDialog = document.getElementById("new-file-dialog");
    const fileNameInput = document.getElementById("new-file-name");
    const fileFolderSelect = document.getElementById("new-file-folder");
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

    function populateFolderOptions() {
        if (!fileFolderSelect) return;
        const folders = new Set(["/"]);
        list.querySelectorAll('.tree-item--folder[data-path]').forEach(el => {
            folders.add(el.dataset.path);
        });
        const sorted = Array.from(folders).sort();
        fileFolderSelect.innerHTML = sorted
            .map(p => `<option value="${p}">${p}</option>`)
            .join("");
        fileFolderSelect.value = "/";
    }

    async function submitNewFile() {
        const name = (fileNameInput?.value || "").trim();
        if (!name) { showFileError("Name is required"); return; }
        if (name.includes("/")) { showFileError("Name cannot contain /"); return; }
        const folder = fileFolderSelect?.value || "/";
        const path = folder === "/" ? `/${name}` : `${folder}/${name}`;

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

    if (newFileTriggers.length && fileDialog) {
        const openFileDialog = () => {
            clearFileError();
            if (fileNameInput) fileNameInput.value = "";
            populateFolderOptions();
            fileSubmit.disabled = false;
            fileDialog.showModal();
            fileNameInput?.focus();
        };
        newFileTriggers.forEach(el => el.addEventListener("click", openFileDialog));

        fileCancel?.addEventListener("click", () => fileDialog.close());
        fileSubmit?.addEventListener("click", submitNewFile);
        fileNameInput?.addEventListener("keydown", (e) => {
            if (e.key === "Enter") { e.preventDefault(); submitNewFile(); }
        });
        fileNameInput?.addEventListener("input", clearFileError);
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
// Client-side: the tree is a flat indented list, so "collapsed" = hide every
// row whose path sits under the folder. State persists in localStorage and
// re-applies after each htmx swap. While a search/tag filter is active the
// tree is already pruned to matches, so collapse is suspended.
const COLLAPSE_KEY = "tree-collapsed";

function loadCollapsed() {
    try {
        return new Set(JSON.parse(localStorage.getItem(COLLAPSE_KEY) || "[]"));
    } catch (_) {
        return new Set();
    }
}

function saveCollapsed(set) {
    try {
        localStorage.setItem(COLLAPSE_KEY, JSON.stringify([...set]));
    } catch (_) { /* private mode etc. — collapse just won't persist */ }
}

function initCollapse(list) {
    if (list.dataset.filtered === "true") return;

    const collapsed = loadCollapsed();

    // Never hide the active document: expand its ancestors.
    const active = list.dataset.active || "";
    if (active) {
        for (const path of [...collapsed]) {
            if (active.startsWith(path + "/")) collapsed.delete(path);
        }
    }

    function apply() {
        const rows = list.querySelectorAll(".tree-item[data-path]");
        rows.forEach((row) => {
            const path = row.dataset.path;
            let hidden = false;
            for (const c of collapsed) {
                if (path.startsWith(c + "/")) { hidden = true; break; }
            }
            row.hidden = hidden;
            if (row.dataset.kind === "folder") {
                row.classList.toggle("tree-item--collapsed", collapsed.has(path));
            }
        });
    }

    list.addEventListener("click", (e) => {
        const chev = e.target.closest(".tree-item__chev");
        if (!chev) return;
        e.preventDefault();
        e.stopPropagation();
        const row = chev.closest(".tree-item[data-path]");
        if (!row) return;
        const path = row.dataset.path;
        if (collapsed.has(path)) collapsed.delete(path);
        else collapsed.add(path);
        saveCollapsed(collapsed);
        apply();
    }, true);

    apply();
}
