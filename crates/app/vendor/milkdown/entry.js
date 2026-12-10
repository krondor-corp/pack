// Entry for the document editor's Crepe bundle (see build.sh). `editor.js`
// imports the built `/static/milkdown/milkdown.js`.
import { LanguageDescription, LanguageSupport, StreamLanguage } from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { Crepe } from "@milkdown/crepe";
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

// The one way the app builds an editor, so every mount gets the same features.
export function createCrepe(root, defaultValue) {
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

export { Crepe };
