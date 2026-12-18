// Mermaid diagrams: a ```mermaid fenced block renders as its diagram unless
// you're editing inside it (like tables). Clicking the diagram shows the
// code; its Expand button (or a click in reading view) opens the full-window
// viewer. Mermaid itself is large, so it's loaded the first time a note
// contains a diagram. Diagrams follow the light/dark appearance.
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { StateEffect, StateField } from "@codemirror/state";
import { focusChanged, focusTracking, isEditing, setFocused } from "./focus.js";
import { UI_FONT } from "./platform.js";
import { ICONS, openDiagramViewer, svgSize } from "./diagramViewer.js";

/** Redraws diagrams for a new appearance: "dark" or "light", optionally ":<accent>". */
export const setMermaidTheme = StateEffect.define();

const OPEN = /^\s{0,3}(`{3,}|~{3,})\s*mermaid\b/i;

/** Every ```mermaid block: its range, the code inside and where the code starts. */
export function findMermaidBlocks(doc) {
  const blocks = [];
  for (let n = 1; n <= doc.lines; n++) {
    const open = OPEN.exec(doc.line(n).text);
    if (!open) continue;
    const fence = open[1];
    const close = new RegExp(`^\\s{0,3}${fence[0] === "`" ? "`" : "~"}{${fence.length},}\\s*$`);
    let end = n + 1;
    while (end <= doc.lines && !close.test(doc.line(end).text)) end++;
    if (end > doc.lines) break; // unclosed: leave it as plain code
    const codeFrom = n + 1 <= end - 1 ? doc.line(n + 1).from : doc.line(end).from;
    const codeTo = n + 1 <= end - 1 ? doc.line(end - 1).to : codeFrom;
    blocks.push({ from: doc.line(n).from, to: doc.line(end).to, code: doc.sliceString(codeFrom, codeTo), codeFrom });
    n = end;
  }
  return blocks;
}

// ---------- Rendering ----------

let mermaidModule = null;
let configuredStyle = null;
let renderCount = 0;
/** "theme variables\ncode" → {svg} or {error}; diagrams don't re-render on every keystroke elsewhere. */
const cache = new Map();

/** The editor's appearance from the <html> class: "light" or "dark". */
function currentTheme() {
  return globalThis.document?.documentElement.classList.contains("hc-light") ? "light" : "dark";
}

const isDark = (theme) => theme.startsWith("dark");

/**
 * Mermaid's "base" theme coloured from Holocron's palette (the --hc-* variables).
 * With `live` false the built-in palette for `theme` is used instead, so an
 * export can be light while the app is dark.
 */
function themeVariables(theme, live = true) {
  const css = live ? getComputedStyle(document.documentElement) : null;
  const dark = isDark(theme);
  const v = (name, darkFallback, lightFallback) => css?.getPropertyValue(`--hc-${name}`).trim() || (dark ? darkFallback : lightFallback);
  const accent = v("accent", "#5AB4FF", "#1F6FBF");
  const text = v("text", "#D8DBE0", "#2A2E35");
  const surface = v("chip", "#1E222A", "#EBEDF0");
  const raised = v("raised", "#161A20", "#F4F5F7");
  const panel = v("panel", "#1A1D23", "#FFFFFF");
  const border = v("strong-border", "#343A45", "#CDD1D7");
  return {
    darkMode: dark,
    background: raised,
    fontFamily: UI_FONT,
    fontSize: "14px",
    primaryColor: surface,
    primaryTextColor: text,
    primaryBorderColor: accent,
    secondaryColor: panel,
    tertiaryColor: raised,
    lineColor: v("muted", "#8A919D", "#6B7280"),
    textColor: text,
    mainBkg: surface,
    nodeBorder: accent,
    clusterBkg: raised,
    clusterBorder: border,
    edgeLabelBackground: raised,
    actorBkg: surface,
    actorBorder: accent,
    actorTextColor: text,
    signalColor: text,
    signalTextColor: text,
    noteBkgColor: panel,
    noteTextColor: text,
    noteBorderColor: border,
  };
}

// Mermaid's config is global, so each (initialize, render) pair runs alone:
// an image export's config never leaks into an on-screen render.
let queue = Promise.resolve();
function serial(task) {
  const run = queue.then(task, task);
  queue = run.catch(() => {});
  return run;
}

/**
 * Renders (or fetches from the cache) a diagram. `forImage` draws labels as
 * SVG text instead of HTML (<foreignObject> would taint a canvas).
 */
async function renderDiagram(code, theme, { live = true, forImage = false } = {}) {
  const variables = themeVariables(theme, live);
  const style = JSON.stringify(variables) + (forImage ? "\nimage" : "");
  const key = `${style}\n${code}`;
  if (cache.has(key)) return cache.get(key);
  mermaidModule ??= import("mermaid").then((module) => module.default);
  const mermaid = await mermaidModule;
  const result = await serial(async () => {
    if (cache.has(key)) return cache.get(key);
    if (configuredStyle !== style) {
      // initialize() starts from Mermaid's defaults, so the image flags don't stick.
      mermaid.initialize({
        startOnLoad: false,
        securityLevel: "strict", // no click handlers or raw HTML in labels
        theme: "base",
        themeVariables: variables,
        fontFamily: UI_FONT,
        ...(forImage ? { htmlLabels: false, flowchart: { htmlLabels: false } } : {}),
      });
      configuredStyle = style;
    }
    const id = `holocron-mermaid-${++renderCount}`;
    try {
      const { svg } = await mermaid.render(id, code);
      return { svg };
    } catch (error) {
      // A failed render can leave its scratch element behind.
      document.getElementById(`d${id}`)?.remove();
      return { error: String(error?.message ?? error).split("\n").slice(0, 4).join("\n") };
    }
  });
  if (cache.size > 100) cache.delete(cache.keys().next().value);
  cache.set(key, result);
  return result;
}

const PNG_PADDING = 16; // around the diagram, before scaling
const MAX_CANVAS = 16384;

/** The SVG's root tag given a fixed pixel size (Mermaid's is width="100%" with a max-width). */
function withSize(svg, width, height) {
  return svg.replace(/<svg\b[^>]*>/i, (tag) => tag
    .replace(/\s(width|height)\s*=\s*("[^"]*"|'[^']*')/gi, "")
    .replace(/\sstyle\s*=\s*("[^"]*"|'[^']*')/i, "")
    .replace(/^<svg/i, `<svg width="${width}" height="${height}"`));
}

/**
 * A diagram as a PNG: `{ dataUrl, width, height }` (width/height in PNG pixels,
 * i.e. `scale` × the diagram's size plus a small margin). "light" always uses
 * the light palette on white; "dark" uses the dark palette on the editor
 * background. Rejects if Mermaid can't draw the code.
 */
export async function diagramImage(code, { theme = "light", scale = 2 } = {}) {
  const live = isDark(theme) === isDark(currentTheme());
  const { svg, error } = await renderDiagram(code, theme, { live, forImage: true });
  if (!svg) throw new Error(`Mermaid couldn’t draw this diagram: ${error}`);
  const size = svgSize(svg);
  if (!(size.width > 0 && size.height > 0)) throw new Error("The diagram has no size");
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(withSize(svg, size.width, size.height))}`;
  await image.decode();
  const outerW = size.width + 2 * PNG_PADDING;
  const outerH = size.height + 2 * PNG_PADDING;
  const ratio = Math.min(scale, MAX_CANVAS / outerW, MAX_CANVAS / outerH);
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(outerW * ratio);
  canvas.height = Math.round(outerH * ratio);
  const context = canvas.getContext("2d");
  const background = !isDark(theme)
    ? "#FFFFFF"
    : (live && getComputedStyle(document.documentElement).getPropertyValue("--hc-bg").trim()) || "#0F1115";
  context.fillStyle = background;
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.drawImage(image, PNG_PADDING * ratio, PNG_PADDING * ratio, size.width * ratio, size.height * ratio);
  return { dataUrl: canvas.toDataURL("image/png"), width: canvas.width, height: canvas.height };
}

// For smoke scripts (scripts/smoke-diagram-viewer.mjs).
if (globalThis.window) globalThis.window.holocronDiagramImage = diagramImage;

function dataUrlToBlob(dataUrl) {
  const [head, data] = dataUrl.split(",");
  const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type: /data:([^;]+)/.exec(head)?.[1] ?? "image/png" });
}

/** Opens the full-window viewer for a rendered diagram; focus goes back to `view` on close. */
function expandDiagram(view, svg, code, theme) {
  openDiagramViewer({
    svg,
    label: "Diagram viewer",
    copyImage: async () => dataUrlToBlob((await diagramImage(code, { theme })).dataUrl),
    returnFocus(previous) {
      if (previous instanceof HTMLElement && previous.isConnected && previous !== document.body) previous.focus();
      else view.focus();
    },
  });
}

const EDIT_ICON = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>';
const COPY_ICON = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>';
const CHECK_ICON = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="20 6 9 17 4 12"/></svg>';

class MermaidWidget extends WidgetType {
  constructor(block, theme) {
    super();
    this.code = block.code;
    this.codeFrom = block.codeFrom;
    this.theme = theme;
  }
  eq(other) {
    return other.code === this.code && other.theme === this.theme && other.codeFrom === this.codeFrom;
  }
  toDOM(view) {
    const wrapper = document.createElement("div");
    wrapper.className = "cm-mermaid";
    wrapper.dataset.pos = String(this.codeFrom);
    const show = ({ svg, error }) => {
      wrapper.replaceChildren();
      wrapper.expand = null;
      if (svg) {
        wrapper.innerHTML = svg; // sanitised by Mermaid (securityLevel "strict")
        wrapper.expand = () => expandDiagram(view, svg, this.code, this.theme);
        const toolbar = document.createElement("div");
        toolbar.className = "cm-mermaid-toolbar";

        const makeBtn = (cls, icon, label, onClick) => {
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = cls;
          btn.innerHTML = icon;
          btn.title = label;
          btn.setAttribute("aria-label", label);
          btn.addEventListener("mousedown", (event) => {
            event.preventDefault();
            event.stopPropagation();
          });
          btn.addEventListener("click", (event) => {
            event.preventDefault();
            event.stopPropagation();
            onClick(btn);
          });
          return btn;
        };

        const editBtn = makeBtn("cm-mermaid-edit", EDIT_ICON, "Edit diagram code", () => {
          if (view.state.readOnly || !view.state.facet(EditorView.editable)) return;
          view.focus();
          view.dispatch({ selection: { anchor: this.codeFrom }, effects: setFocused.of(true), scrollIntoView: true });
        });
        let copyTimer = null;
        const copyBtn = makeBtn("cm-mermaid-copy", COPY_ICON, "Copy diagram SVG", (btn) => {
          void navigator.clipboard?.writeText(svg).catch(() => {});
          btn.classList.add("is-copied");
          btn.innerHTML = CHECK_ICON;
          if (copyTimer) clearTimeout(copyTimer);
          copyTimer = setTimeout(() => {
            btn.classList.remove("is-copied");
            btn.innerHTML = COPY_ICON;
          }, 1400);
        });
        const expandBtn = makeBtn("cm-mermaid-expand", ICONS.expand, "Expand diagram", () => {
          wrapper.expand?.();
        });
        toolbar.append(editBtn, copyBtn, expandBtn);
        wrapper.appendChild(toolbar);
      } else {
        const message = document.createElement("div");
        message.className = "cm-mermaid-error";
        message.textContent = `Mermaid couldn’t draw this diagram: ${error}`;
        wrapper.appendChild(message);
      }
      view.requestMeasure();
    };
    const cached = cache.get(`${JSON.stringify(themeVariables(this.theme))}\n${this.code}`);
    if (cached) show(cached);
    else {
      const loading = document.createElement("div");
      loading.className = "cm-mermaid-loading";
      loading.textContent = "Drawing diagram…";
      wrapper.appendChild(loading);
      void renderDiagram(this.code, this.theme).then(show);
    }
    return wrapper;
  }
  ignoreEvent(event) {
    // The toolbar handles its own events (keys on the focused button too).
    return event.target instanceof Element && event.target.closest(".cm-mermaid-toolbar") !== null;
  }
}

function editingKey(state, blocks) {
  let key = "";
  for (let i = 0; i < blocks.length; i++) {
    if (isEditing(state, blocks[i].from, blocks[i].to)) key += i + ",";
  }
  return key;
}

function build(state, blocks, theme) {
  const decorations = [];
  for (const block of blocks) {
    if (!block.code.trim() || isEditing(state, block.from, block.to)) continue;
    decorations.push(Decoration.replace({ widget: new MermaidWidget(block, theme), block: true }).range(block.from, block.to));
  }
  return Decoration.set(decorations, true);
}

const mermaidField = StateField.define({
  create(state) {
    const theme = currentTheme();
    const blocks = findMermaidBlocks(state.doc);
    return { theme, blocks, editing: editingKey(state, blocks), decorations: build(state, blocks, theme) };
  },
  update(value, transaction) {
    let theme = value.theme;
    for (const effect of transaction.effects) if (effect.is(setMermaidTheme)) theme = effect.value;
    const themeChanged = theme !== value.theme;
    if (!themeChanged && !transaction.docChanged && !transaction.selection && !focusChanged(transaction)) return value;
    const blocks = transaction.docChanged ? findMermaidBlocks(transaction.state.doc) : value.blocks;
    if (!transaction.docChanged && !themeChanged && blocks.length === 0) return value;
    const editing = editingKey(transaction.state, blocks);
    if (!transaction.docChanged && !themeChanged && editing === value.editing) return value;
    return { theme, blocks, editing, decorations: build(transaction.state, blocks, theme) };
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.decorations),
});

const readOnly = (view) => view.state.readOnly || !view.state.facet(EditorView.editable);

/** The diagram (of this editor, not a nested embed's) an event happened on. */
function diagramAt(event, view) {
  if (!(event.target instanceof Element) || event.target.closest(".cm-mermaid-toolbar")) return null;
  const diagram = event.target.closest(".cm-mermaid");
  return diagram && diagram.closest(".cm-editor") === view.dom ? diagram : null;
}

const mermaidClicks = EditorView.domEventHandlers({
  mousedown(event, view) {
    if (event.button !== 0) return false;
    const diagram = diagramAt(event, view);
    if (!diagram || readOnly(view)) return false;
    event.preventDefault();
    view.focus();
    view.dispatch({ selection: { anchor: Number(diagram.dataset.pos) }, effects: setFocused.of(true), scrollIntoView: true });
    return true;
  },
  // Reading view and embeds can't edit, so a click expands the diagram instead.
  click(event, view) {
    if (event.button !== 0 || !readOnly(view)) return false;
    const diagram = diagramAt(event, view);
    if (!diagram?.expand) return false;
    diagram.expand();
    return true;
  },
  mouseover(event, view) {
    const diagram = diagramAt(event, view);
    if (diagram) diagram.title = !diagram.expand ? "" : readOnly(view) ? "Click to expand the diagram" : "Click to edit the diagram";
    return false;
  },
});

const mermaidTheme = EditorView.baseTheme({
  ".cm-mermaid": {
    position: "relative",
    display: "flex",
    justifyContent: "center",
    padding: "16px",
    margin: "4px 0",
    borderRadius: "8px",
    border: "1px solid var(--hc-border)",
    background: "var(--hc-raised)",
    overflowX: "auto",
    cursor: "pointer",
  },
  ".cm-mode-reading .cm-mermaid": { cursor: "zoom-in" },
  ".cm-mermaid svg": { maxWidth: "100%", height: "auto" },
  ".cm-mermaid-toolbar": {
    position: "absolute",
    top: "6px",
    right: "6px",
    display: "flex",
    gap: "4px",
    opacity: "0",
    transition: "opacity 120ms",
    pointerEvents: "none",
  },
  ".cm-mode-reading .cm-mermaid-edit": { display: "none" },
  ".cm-mermaid:hover .cm-mermaid-toolbar, .cm-mermaid-toolbar:focus-within": { opacity: "1", pointerEvents: "auto" },
  ".cm-mermaid-toolbar button": {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    width: "28px",
    height: "28px",
    padding: "0",
    border: "1px solid var(--hc-border)",
    borderRadius: "6px",
    background: "var(--hc-panel)",
    color: "var(--hc-muted)",
    cursor: "pointer",
    boxShadow: "0 1px 3px rgba(0, 0, 0, 0.12)",
    transition: "color 0.12s, background-color 0.12s, border-color 0.12s",
  },
  ".cm-mermaid-toolbar button:hover": { color: "var(--hc-text)", background: "var(--hc-chip)" },
  ".cm-mermaid-toolbar button.is-copied": { color: "var(--hc-synced, #3DD68C)", borderColor: "var(--hc-synced, #3DD68C)" },
  ".cm-mermaid-toolbar button:focus-visible": { outline: "2px solid var(--hc-accent)", outlineOffset: "1px" },
  ".cm-mermaid-toolbar svg": { width: "16px", height: "16px", maxWidth: "none" },
  ".cm-mermaid-loading": { color: "var(--hc-muted)", fontFamily: UI_FONT, fontSize: "13px" },
  ".cm-mermaid-error": {
    color: "var(--hc-danger, #FF6B70)",
    backgroundColor: "color-mix(in srgb, var(--hc-danger, #FF6B70) 10%, transparent)",
    border: "1px solid color-mix(in srgb, var(--hc-danger, #FF6B70) 32%, transparent)",
    borderRadius: "6px",
    padding: "8px 12px",
    fontFamily: UI_FONT,
    fontSize: "13px",
    whiteSpace: "pre-wrap",
    alignSelf: "flex-start",
  },
});

export const mermaidDiagrams = [focusTracking, mermaidField, mermaidClicks, mermaidTheme];
