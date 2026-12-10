// Entry for the document editor's Crepe bundle (see build.sh). The workspace
// app imports the built `/static/milkdown/milkdown.js` and calls `mount`.
import { LanguageDescription, LanguageSupport, StreamLanguage } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { Crepe } from "@milkdown/crepe";
import { editorViewCtx } from "@milkdown/kit/core";
import "@milkdown/crepe/theme/common/style.css";
import "@milkdown/crepe/theme/frame.css";
import "@milkdown/crepe/theme/frame-dark.css";
import "katex/dist/katex.min.css";

// Mermaid has no CodeMirror grammar; this plain mode only puts it in the
// code block's language picker.
const mermaidLanguage = LanguageDescription.of({
  name: "mermaid",
  alias: ["mmd"],
  load: async () =>
    new LanguageSupport(
      StreamLanguage.define({
        token(stream) {
          stream.skipToEnd();
          return null;
        },
      }),
    ),
});

// Mermaid is large, so it loads on the first diagram, in its own chunks.
let mermaidLoading = null;
function loadMermaid() {
  if (!mermaidLoading) {
    mermaidLoading = import("mermaid").then(({ default: mermaid }) => {
      mermaid.initialize({
        startOnLoad: false,
        // Strict: no scripts or click handlers from diagram source.
        securityLevel: "strict",
        theme: document.documentElement.classList.contains("dark") ? "dark" : "default",
      });
      return mermaid;
    });
  }
  return mermaidLoading;
}

let diagramSeq = 0;

function renderMermaid(source, applyPreview) {
  const id = `pack-mermaid-${++diagramSeq}`;
  const box = document.createElement("div");
  box.className = "pack-diagram";
  loadMermaid()
    .then(async (mermaid) => {
      // parse() throws on bad syntax before render() can leave its own
      // error graphic in the page.
      await mermaid.parse(source);
      const { svg } = await mermaid.render(id, source);
      box.innerHTML = svg;
    })
    .catch((err) => {
      document.getElementById(id)?.remove();
      document.getElementById(`d${id}`)?.remove();
      box.classList.add("pack-diagram--error");
      box.textContent = String((err && err.message) || err);
    })
    .finally(() => applyPreview(box));
}

// Preview hook for code blocks: a `mermaid` block renders as its diagram.
// Returning undefined marks the preview as async; null means no preview.
function renderPreview(language, content, applyPreview) {
  if ((language || "").toLowerCase() !== "mermaid" || !content.trim()) return null;
  renderMermaid(content, applyPreview);
  return undefined;
}

function createCrepe(root, defaultValue) {
  return new Crepe({
    root,
    defaultValue,
    featureConfigs: {
      [Crepe.Feature.CodeMirror]: {
        languages: [...languages, mermaidLanguage],
        renderPreview,
        previewLabel: "Diagram",
      },
    },
  });
}

// Mount an editor in `el`. The workspace (Rust) owns loading and saving;
// this owns everything that touches the editor's DOM.
//
//   opts.onChange(markdown)             every edit after mount
//   opts.onOpenRef(entity, id, newTab)  a `ref:` link was clicked
//   opts.readOnly                       mount locked
//
// Returns { getMarkdown, setReadOnly, focus, destroy }. Every listener this
// adds outside `el` is removed by destroy().
export async function mount(el, markdown, opts = {}) {
  const crepe = createCrepe(el, markdown);
  let ready = false;
  crepe.on((l) =>
    l.markdownUpdated((_ctx, md) => {
      if (ready && opts.onChange) opts.onChange(md);
    }),
  );
  await crepe.create();
  ready = true;

  const listeners = new AbortController();
  const signal = listeners.signal;
  const pm = () => el.querySelector(".ProseMirror");
  const setReadOnly = (locked) => {
    crepe.setReadonly(!!locked);
  };
  if (opts.readOnly) setReadOnly(true);

  // Replace the `@query` before the caret with a link to the picked document.
  const insertRef = (queryLength, display, href) =>
    crepe.editor.action((ctx) => {
      const view = ctx.get(editorViewCtx);
      const { state } = view;
      const to = state.selection.from;
      const link = state.schema.marks.link.create({ href });
      const tr = state.tr.replaceWith(to - queryLength - 1, to, state.schema.text(display, [link]));
      // The space after the link is plain text, so typing on does not extend it.
      tr.removeStoredMark(state.schema.marks.link).insertText(" ");
      view.dispatch(tr.scrollIntoView());
      view.focus();
    });
  const closePicker = refPicker(el, signal, insertRef);
  // A link's target, read from the document: the editor does not put
  // schemes it does not know (`ref:`) in the rendered href.
  const hrefOf = (anchor) =>
    crepe.editor.action((ctx) => {
      const view = ctx.get(editorViewCtx);
      try {
        const node = view.state.doc.nodeAt(view.posAtDOM(anchor, 0));
        return node?.marks.find((m) => m.type.name === "link")?.attrs.href || "";
      } catch {
        return "";
      }
    });
  refLinks(el, signal, opts.onOpenRef, hrefOf);
  pinScrollOnClick(el, signal);

  return {
    getMarkdown: () => crepe.getMarkdown(),
    setReadOnly,
    focus: () => pm()?.focus(),
    destroy: () => {
      ready = false;
      listeners.abort();
      closePicker();
      return crepe.destroy();
    },
  };
}

// ProseMirror scrolls the selection into view after every click, which,
// because the scroll container has large padding, nudges it downward each
// time. Pin the scroll position on pointerdown and hold it briefly; wheel,
// touch and keyboard input release the pin so real scrolling still works.
function pinScrollOnClick(el, signal) {
  const body = el.closest(".editor-body");
  if (!body) return;
  let pinnedTop = null;
  let pinUntil = 0;
  let rafId = 0;
  const clearPin = () => {
    pinnedTop = null;
    pinUntil = 0;
  };
  function enforce() {
    if (pinnedTop === null || signal.aborted || performance.now() > pinUntil) {
      clearPin();
      rafId = 0;
      return;
    }
    if (body.scrollTop !== pinnedTop) body.scrollTop = pinnedTop;
    rafId = requestAnimationFrame(enforce);
  }
  window.addEventListener(
    "pointerdown",
    () => {
      pinnedTop = body.scrollTop;
      pinUntil = performance.now() + 600;
      if (!rafId) rafId = requestAnimationFrame(enforce);
    },
    { capture: true, signal },
  );
  window.addEventListener("wheel", clearPin, { capture: true, passive: true, signal });
  window.addEventListener("touchstart", clearPin, { capture: true, passive: true, signal });
  window.addEventListener("keydown", clearPin, { capture: true, signal });
}

// Ref links (`[title](ref:doc:<id>)`, inserted by the @ picker) use a scheme
// the browser can't follow, so clicks are handed to the app.
//
// Never mutate the DOM inside .ProseMirror here: its own observer re-renders
// on foreign mutations, and an earlier version that stamped the anchors
// livelocked the page. Pointer events are intercepted at window capture,
// before the editor (caret placement, link tooltip) sees them.
function refLinks(el, signal, onOpenRef, hrefOf) {
  const refOf = (target) => {
    const a = target && target.closest && el.contains(target) && target.closest(".ProseMirror a");
    const match = a && hrefOf(a).match(/^ref:([^:]+):(.+)$/);
    return match ? { entity: match[1], id: match[2] } : null;
  };
  const block = (e) => {
    if (!refOf(e.target)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  window.addEventListener("pointerdown", block, { capture: true, signal });
  window.addEventListener("mousedown", block, { capture: true, signal });
  window.addEventListener(
    "click",
    (e) => {
      const ref = refOf(e.target);
      if (!ref) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      const newTab = e.metaKey || e.ctrlKey || e.button === 1;
      if (onOpenRef) onOpenRef(ref.entity, ref.id, newTab);
    },
    { capture: true, signal },
  );
}

// The `@` picker: typing `@query` in the editor offers matching documents
// and inserts the pick as a ref link. Returns a function that closes it.
function refPicker(el, signal, insertRef) {
  const TRIGGER = /(?:^|\s)@([^@\s\n]*)$/;
  const dropdown = document.createElement("div");
  dropdown.className = "ref-picker";
  dropdown.hidden = true;
  document.body.appendChild(dropdown);

  let hits = [];
  let activeIndex = 0;
  let ctx = null; // { textNode, triggerEnd, query }
  let queryToken = 0;
  let lastQuery = null;

  function close() {
    dropdown.hidden = true;
    dropdown.replaceChildren();
    hits = [];
    activeIndex = 0;
    ctx = null;
    lastQuery = null;
  }
  const isOpen = () => ctx !== null;

  function render() {
    dropdown.replaceChildren();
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
      item.append(title, path);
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
      if (!res.ok) return close();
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
    if (hit && ctx) insertRef(ctx.query.length, hit.display, hit.ref);
    close();
  }

  // The selection may sit on an element with a child offset; find the text
  // node the caret is really in.
  function resolveTextNode(range) {
    const node = range.startContainer;
    const offset = range.startOffset;
    if (node.nodeType === Node.TEXT_NODE) return { node, offset };
    if (node.nodeType === Node.ELEMENT_NODE) {
      const prev = node.childNodes[offset - 1];
      const child = prev || node.childNodes[offset];
      if (child && child.nodeType === Node.TEXT_NODE) {
        return { node: child, offset: child === prev ? child.textContent.length : 0 };
      }
      const t = document.createTreeWalker(node, NodeFilter.SHOW_TEXT).nextNode();
      if (t) return { node: t, offset: t.textContent.length };
    }
    return null;
  }

  function detect() {
    const pm = el.querySelector(".ProseMirror");
    const sel = window.getSelection();
    const range = sel && sel.rangeCount > 0 && sel.isCollapsed ? sel.getRangeAt(0) : null;
    const resolved = pm && range && pm.contains(range.startContainer) ? resolveTextNode(range) : null;
    const match = resolved && (resolved.node.textContent || "").slice(0, resolved.offset).match(TRIGGER);
    if (!match) {
      if (isOpen()) close();
      return;
    }
    const query = match[1];
    ctx = {
      textNode: resolved.node,
      triggerEnd: resolved.offset,
      query,
    };
    if (query !== lastQuery) {
      lastQuery = query;
      runQuery(query);
    } else {
      position();
    }
  }

  // selectionchange fires after every caret move and survives ProseMirror's
  // re-renders, which can swallow bubbled input events. Defer one tick so
  // ProseMirror has reconciled its DOM and selection first.
  let scheduled = false;
  function scheduleDetect() {
    if (scheduled) return;
    scheduled = true;
    Promise.resolve().then(() => {
      scheduled = false;
      if (!signal.aborted) detect();
    });
  }

  document.addEventListener(
    "selectionchange",
    () => {
      const sel = window.getSelection();
      if (sel && sel.rangeCount > 0 && el.contains(sel.getRangeAt(0).startContainer)) scheduleDetect();
    },
    { signal },
  );
  el.addEventListener("input", scheduleDetect, { signal });
  el.addEventListener("keyup", scheduleDetect, { signal });
  el.addEventListener(
    "keydown",
    (e) => {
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
    },
    { capture: true, signal },
  );
  document.addEventListener(
    "mousedown",
    (e) => {
      if (isOpen() && !dropdown.contains(e.target)) close();
    },
    { signal },
  );
  window.addEventListener("scroll", () => isOpen() && position(), { capture: true, signal });
  window.addEventListener("resize", () => isOpen() && position(), { signal });

  return () => {
    close();
    dropdown.remove();
  };
}
