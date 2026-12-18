// Live preview: renders markdown in place and reveals the raw syntax only on
// the lines the cursor is on (Obsidian-style). Everything here is decoration;
// the document text is never changed except by explicit clicks (checkboxes).
import { Decoration, EditorView, ViewPlugin, WidgetType, keymap } from "@codemirror/view";
import { Facet, Prec, StateEffect, StateField } from "@codemirror/state";
import { syntaxTree } from "@codemirror/language";
import { embedDepth, parseEmbed } from "./embeds.js";
import { isImageEmbed } from "./images.js";
import { isMediaEmbed } from "./media.js";
import { inlineElement, inlineImage, inlineMark, pairInlineTags } from "./html.js";
import { toggledTaskStatus } from "./commands.js";
import { foldStatus } from "./folds.js";
import { isKnownNoteTarget } from "./completions.js";
import { modKey } from "./platform.js";

// ---------- Widgets ----------

/** Checkbox states beyond [ ] and [x], as popular Obsidian themes draw them. */
const TASK_STATES = {
  " ": "open", x: "done", X: "done",
  "-": "cancelled", "/": "partial", ">": "forwarded", "<": "scheduled",
  "!": "important", "?": "question", "*": "star",
};

class CheckboxWidget extends WidgetType {
  constructor(state, ticking = false) {
    super();
    this.state = state;
    this.ticking = ticking;
  }
  eq(other) {
    return other.state === this.state;
  }
  toDOM() {
    const name = TASK_STATES[this.state] ?? "done";
    const box = document.createElement("span");
    box.className = `cm-task-checkbox cm-task-${name}` + (this.state === " " ? "" : " is-checked") + (this.ticking && this.state !== " " ? " is-ticking" : "");
    box.setAttribute("role", "checkbox");
    box.setAttribute("aria-checked", this.state === " " ? "false" : this.state === "/" ? "mixed" : "true");
    box.setAttribute("aria-label", name);
    return box;
  }
  ignoreEvent() {
    return false;
  }
}

class FootnoteRefWidget extends WidgetType {
  constructor(number, label) {
    super();
    this.number = number;
    this.label = label;
  }
  eq(other) {
    return other.number === this.number && other.label === this.label;
  }
  toDOM() {
    const ref = document.createElement("sup");
    ref.className = "cm-footnote-ref";
    ref.textContent = String(this.number);
    ref.dataset.footnote = this.label;
    return ref; // footnotes.js shows the footnote's text on hover
  }
  ignoreEvent() {
    return false;
  }
}

class FootnoteDefWidget extends WidgetType {
  constructor(number, label) {
    super();
    this.number = number;
    this.label = label;
  }
  eq(other) {
    return other.number === this.number && other.label === this.label;
  }
  toDOM() {
    const marker = document.createElement("span");
    marker.className = "cm-footnote-def-marker";
    marker.textContent = `${this.number}.`;
    marker.dataset.footnoteBack = this.label;
    marker.title = "Back to the reference";
    return marker;
  }
  ignoreEvent() {
    return false;
  }
}

class BreakWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const node = document.createElement("span");
    node.className = "cm-html-br";
    return node;
  }
}

class FoldChevronWidget extends WidgetType {
  constructor(header, folded, label) {
    super();
    this.header = header;
    this.folded = folded;
    this.label = label;
  }
  eq(other) {
    return other.header === this.header && other.folded === this.folded && other.label === this.label;
  }
  toDOM() {
    const wrapper = document.createElement("span");
    wrapper.className = "cm-summary";
    wrapper.dataset.foldHeader = String(this.header);
    const chevron = document.createElement("span");
    chevron.className = "cm-fold-chevron" + (this.folded ? " is-folded" : "");
    wrapper.appendChild(chevron);
    if (this.label) wrapper.appendChild(document.createTextNode(this.label));
    return wrapper;
  }
  ignoreEvent() {
    return false;
  }
}

/** Bullet glyphs by nesting level, as in Word and Obsidian: •, ◦, ▪, then repeating. */
const BULLET_GLYPHS = ["•", "◦", "▪"];

class BulletWidget extends WidgetType {
  constructor(level = 0) {
    super();
    this.glyph = BULLET_GLYPHS[level % BULLET_GLYPHS.length];
  }
  eq(other) {
    return other.glyph === this.glyph;
  }
  toDOM() {
    const bullet = document.createElement("span");
    bullet.className = "cm-bullet";
    bullet.textContent = this.glyph;
    return bullet;
  }
}

// ---------- List indentation ----------
// Nested items are indented by nesting level, not by the literal spaces in
// the file: in a proportional font a space is narrow, so "  - " barely moved
// while "\t- " moved twice as far. Wrapped lines hang under the item's text.

/** Indent per nesting level. */
export const LIST_INDENT_EM = 1.5;

/** Width of the rendered marker plus the space after it (bullet, "12.", or checkbox), as CSS. */
export function listMarkerWidth(markerText, isTask) {
  if (isTask) return "calc(24px + 0.3em)"; // 16px box + 8px margin, then the space after "]"
  const ordered = /^(\d+)[.)]$/.exec(markerText);
  if (ordered) return `${(ordered[1].length * 0.56 + 0.3 + 0.3).toFixed(2)}em`;
  return "1.2em"; // bullet glyph (0.9em) + space
}

/** Nesting level of a ListItem node: 0 for a top-level item. */
export function listLevel(node) {
  let level = 0;
  for (let parent = node.parent; parent; parent = parent.parent) if (parent.name === "ListItem") level++;
  return level;
}

class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const rule = document.createElement("span");
    rule.className = "cm-hr";
    return rule;
  }
}

const SVG_ATTRS = 'viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"';
const FOLD_CHEVRON_SVG = `<svg width="13" height="13" ${SVG_ATTRS}><polyline points="6 9 12 15 18 9"/></svg>`;

/** Semantic Lucide-style icons for callout types (REQUIREMENTS ED-17). */
const CALLOUT_ICONS = {
  note: `<svg width="15" height="15" ${SVG_ATTRS}><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>`,
  info: `<svg width="15" height="15" ${SVG_ATTRS}><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>`,
  abstract: `<svg width="15" height="15" ${SVG_ATTRS}><rect width="8" height="4" x="8" y="2" rx="1"/><path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><path d="M12 11h4"/><path d="M12 16h4"/><path d="M8 11h.01"/><path d="M8 16h.01"/></svg>`,
  todo: `<svg width="15" height="15" ${SVG_ATTRS}><path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"/><polyline points="22 4 12 14.01 9 11.01"/></svg>`,
  tip: `<svg width="15" height="15" ${SVG_ATTRS}><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/></svg>`,
  success: `<svg width="15" height="15" ${SVG_ATTRS}><polyline points="20 6 9 17 4 12"/></svg>`,
  question: `<svg width="15" height="15" ${SVG_ATTRS}><circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/></svg>`,
  example: `<svg width="15" height="15" ${SVG_ATTRS}><line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/></svg>`,
  warning: `<svg width="15" height="15" ${SVG_ATTRS}><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>`,
  failure: `<svg width="15" height="15" ${SVG_ATTRS}><line x1="18" x2="6" y1="6" y2="18"/><line x1="6" x2="18" y1="6" y2="18"/></svg>`,
  danger: `<svg width="15" height="15" ${SVG_ATTRS}><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>`,
  bug: `<svg width="15" height="15" ${SVG_ATTRS}><path d="m8 2 1.88 1.88"/><path d="M14.12 3.88 16 2"/><path d="M9 7.13v-1a3.003 3.003 0 1 1 6 0v1"/><path d="M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6"/><path d="M12 20v-9"/><path d="M6.53 9C4.6 8.8 3 7.1 3 5"/><path d="M6 13H2"/><path d="M3 21c0-2.1 1.7-3.9 3.8-4"/><path d="M20.97 5c0 2.1-1.6 3.8-3.5 4"/><path d="M22 13h-4"/><path d="M17.2 17c2.1.1 3.8 1.9 3.8 4"/></svg>`,
  quote: `<svg width="15" height="15" ${SVG_ATTRS}><path d="M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z"/><path d="M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h.75c0 2.25.25 4-2.75 4v3c0 1 0 1 1 1z"/></svg>`,
};

function calloutIconSvg(type) {
  const key = type.toLowerCase();
  if (CALLOUT_ICONS[key]) return CALLOUT_ICONS[key];
  if (key === "summary") return CALLOUT_ICONS.abstract;
  if (key === "hint") return CALLOUT_ICONS.tip;
  if (key === "check" || key === "done") return CALLOUT_ICONS.success;
  if (key === "help" || key === "faq") return CALLOUT_ICONS.question;
  if (key === "caution" || key === "attention") return CALLOUT_ICONS.warning;
  if (key === "fail" || key === "missing") return CALLOUT_ICONS.failure;
  if (key === "error") return CALLOUT_ICONS.danger;
  if (key === "cite") return CALLOUT_ICONS.quote;
  return CALLOUT_ICONS.note;
}

class CalloutTitleWidget extends WidgetType {
  constructor(type, showLabel, fold) {
    super();
    this.type = type;
    this.showLabel = showLabel;
    this.fold = fold; // { header, folded } for foldable callouts
  }
  eq(other) {
    return other.type === this.type && other.showLabel === this.showLabel
      && other.fold?.header === this.fold?.header && other.fold?.folded === this.fold?.folded;
  }
  toDOM() {
    const title = document.createElement("span");
    title.className = "cm-callout-title";
    if (this.fold) {
      title.dataset.foldHeader = String(this.fold.header);
      title.classList.add("is-foldable");
      const chevron = document.createElement("span");
      chevron.className = "cm-fold-chevron" + (this.fold.folded ? " is-folded" : "");
      chevron.innerHTML = FOLD_CHEVRON_SVG;
      title.appendChild(chevron);
    }
    const icon = document.createElement("span");
    icon.className = "cm-callout-icon";
    icon.innerHTML = calloutIconSvg(this.type);
    title.appendChild(icon);
    if (this.showLabel) {
      title.appendChild(document.createTextNode(this.type.charAt(0).toUpperCase() + this.type.slice(1)));
    }
    return title;
  }
  ignoreEvent() {
    return false; // clicks fold and unfold
  }
}

const bullets = BULLET_GLYPHS.map((_, level) => new BulletWidget(level));
const rule = new RuleWidget();

const CALLOUT_FAMILIES = {
  note: "blue", info: "blue", abstract: "blue", summary: "blue", todo: "blue",
  tip: "green", hint: "green", success: "green", check: "green", done: "green",
  question: "purple", help: "purple", faq: "purple", example: "purple",
  warning: "yellow", caution: "yellow", attention: "yellow",
  failure: "red", fail: "red", missing: "red", danger: "red", error: "red", bug: "red",
  quote: "gray", cite: "gray",
};

// ---------- Helpers ----------

/** Line numbers touched by the selection (only while the editor has focus). */
export function activeLines(view) {
  const lines = new Set();
  if (!view.hasFocus || !view.state.facet(EditorView.editable)) return lines;
  const { doc, selection } = view.state;
  const ranges = [...selection.ranges];
  for (const extra of view.state.facet(rawBlocks)) ranges.push(...extra(view.state));
  for (const range of ranges) {
    const first = doc.lineAt(range.from).number;
    const last = doc.lineAt(range.to).number;
    for (let n = first; n <= last; n++) lines.add(n);
  }
  return lines;
}

/** Functions (state) => [{ from, to }] of blocks shown raw as a whole while edited (e.g. $$ math). */
export const rawBlocks = Facet.define();

/** Per view: numbers of the image/embed lines collapsed to zero height. */
const collapsedLines = new WeakMap();

/**
 * Up/Down would skip a collapsed (zero-height) image or embed line, leaving
 * its syntax unreachable from the keyboard. Stop on it instead; that makes
 * it active, so it expands to show the raw text.
 */
function stepOntoCollapsedLine(view, dir, extend) {
  const { state } = view;
  const range = state.selection.main;
  if (state.selection.ranges.length > 1 || (!extend && !range.empty)) return false;
  const target = state.doc.lineAt(range.head).number + dir;
  if (!collapsedLines.get(view)?.has(target)) return false;
  const head = state.doc.line(target).from;
  view.dispatch({ selection: { anchor: extend ? range.anchor : head, head }, scrollIntoView: true, userEvent: "select" });
  return true;
}

const collapsedLineKeys = Prec.highest(keymap.of([
  { key: "ArrowDown", run: (view) => stepOntoCollapsedLine(view, 1, false), shift: (view) => stepOntoCollapsedLine(view, 1, true) },
  { key: "ArrowUp", run: (view) => stepOntoCollapsedLine(view, -1, false), shift: (view) => stepOntoCollapsedLine(view, -1, true) },
]));

// Settings › Show markdown: "Under cursor" (spans) or "Whole line". The module
// value seeds new editor states, so it survives switching notes.
let revealSpans = false;
export const setRevealSpans = StateEffect.define();
const revealSpansField = StateField.define({
  create: () => revealSpans,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setRevealSpans)) value = effect.value;
    return value;
  },
});

/** Switches the reveal mode for this and every later editor state. */
export function setRevealMode(view, mode) {
  const next = mode === "span";
  revealSpans = next;
  if (view.state.field(revealSpansField, false) === next) return;
  view.dispatch({ effects: setRevealSpans.of(next) });
}

/** Per-document cache for full-doc scans (reference link defs, footnotes). */
const docMetaCache = new WeakMap();
function docMeta(doc) {
  let meta = docMetaCache.get(doc);
  if (!meta) {
    meta = { definitions: null, firstDefinition: undefined, footnoteNumbers: null };
    docMetaCache.set(doc, meta);
  }
  return meta;
}

function buildDecorations(view) {
  const { state } = view;
  const { doc } = state;
  const active = activeLines(view);
  const decorations = [];

  const isActive = (pos) => active.has(doc.lineAt(pos).number);
  // Inline markup (links, emphasis, code) shows raw on an active line — or, with
  // revealMarkup "span", only where the selection touches that element.
  const spans = state.field(revealSpansField, false) ?? false;
  const editing = (from, to) => isActive(from) && (!spans || state.selection.ranges.some((r) => r.from <= to && r.to >= from));
  const anyLineActive = (from, to) => {
    const first = doc.lineAt(from).number;
    const last = doc.lineAt(to).number;
    for (let n = first; n <= last; n++) if (active.has(n)) return true;
    return false;
  };
  const hide = (from, to) => {
    if (to > from) decorations.push(Decoration.replace({}).range(from, to));
  };
  const replaceWith = (from, to, widget) => {
    decorations.push(Decoration.replace({ widget }).range(from, to));
  };
  const mark = (from, to, spec) => {
    if (to > from) decorations.push(Decoration.mark(spec).range(from, to));
  };
  const formatting = (from, to) => mark(from, to, { class: "cm-formatting" });
  const lineClass = (pos, cls) => {
    decorations.push(Decoration.line({ class: cls }).range(doc.lineAt(pos).from));
  };
  /** Adds `cls` to every line of [from, to], with -first/-last modifiers. */
  const blockLines = (from, to, cls) => {
    const first = doc.lineAt(from).number;
    const last = doc.lineAt(Math.max(from, to - (to > from && doc.sliceString(to - 1, to) === "\n" ? 1 : 0))).number;
    for (let n = first; n <= last; n++) {
      let classes = cls;
      if (n === first) classes += ` ${cls}-first`;
      if (n === last) classes += ` ${cls}-last`;
      decorations.push(Decoration.line({ class: classes }).range(doc.line(n).from));
    }
  };
  /** Hides a block marker (#, >, -) plus the single space after it. */
  const hideMarkerAndSpace = (from, to) => {
    hide(from, doc.sliceString(to, to + 1) === " " ? to + 1 : to);
  };
  // Lines whose only content is images/embeds: once their syntax is hidden
  // the empty source line is collapsed so no blank line sits above the widget.
  const mediaRanges = new Map();
  const hideMedia = (from, to) => {
    hide(from, to);
    const line = doc.lineAt(from);
    if (!mediaRanges.has(line.number)) mediaRanges.set(line.number, []);
    mediaRanges.get(line.number).push([from - line.from, to - line.from]);
  };
  const inCode = (pos) => {
    for (let node = syntaxTree(state).resolveInner(pos, 1); node; node = node.parent) {
      if (/^(FencedCode|CodeBlock|InlineCode|Frontmatter)$/.test(node.name)) return true;
    }
    return false;
  };

  // Reference link definitions ([ref]: url) and footnote numbers, cached per doc version.
  const meta = docMeta(doc);
  const linkDefinitions = () => {
    if (!meta.definitions) {
      const definitions = new Map();
      for (const match of doc.toString().matchAll(/^ {0,3}\[([^\]^][^\]]*)\]:\s*<?(\S+?)>?(?:\s+["'(].*)?$/gm)) {
        const key = match[1].trim().toLowerCase();
        if (!definitions.has(key)) definitions.set(key, match[2]);
      }
      meta.definitions = definitions;
    }
    return meta.definitions;
  };
  // The first footnote definition gets a "Footnotes" heading in reading view.
  const firstFootnoteLine = () => {
    if (meta.firstDefinition === undefined) {
      const match = /^\[\^[^\]]+\]:/m.exec(doc.toString());
      meta.firstDefinition = match ? doc.lineAt(match.index).number : null;
    }
    return meta.firstDefinition;
  };
  const footnoteNumber = (label) => {
    if (!meta.footnoteNumbers) {
      const footnoteNumbers = new Map();
      for (const match of doc.toString().matchAll(/\[\^([^\]\s]+)\](?!:)/g)) {
        if (!footnoteNumbers.has(match[1])) footnoteNumbers.set(match[1], footnoteNumbers.size + 1);
      }
      meta.footnoteNumbers = footnoteNumbers;
    }
    return meta.footnoteNumbers.get(label) ?? "?";
  };

  const htmlTags = []; // inline HTML tags in the range being scanned
  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter(node) {
        const name = node.name;
        const parent = node.node.parent;

        if (/^ATXHeading[1-6]$/.test(name)) {
          lineClass(node.from, `cm-h cm-h${name.slice(-1)}`);
          return;
        }
        if (name === "SetextHeading1" || name === "SetextHeading2") {
          lineClass(node.from, `cm-h cm-h${name.slice(-1)}`);
          return;
        }

        switch (name) {
          case "HeaderMark": {
            if (!parent || !parent.name.startsWith("ATXHeading")) {
              formatting(node.from, node.to);
              break;
            }
            if (isActive(node.from) && node.from === doc.lineAt(node.from).from) {
              // The opening #s (and their space) hang in the left margin, so the
              // heading text stays where it was before the line became active.
              const end = doc.sliceString(node.to, node.to + 1) === " " ? node.to + 1 : node.to;
              mark(node.from, end, {
                class: "cm-formatting cm-formatting-header cm-formatting-hanging",
                attributes: { style: `margin-left: -${end - node.from}ch` },
              });
              lineClass(node.from, "cm-h-editing");
            } else if (isActive(node.from)) {
              mark(node.from, node.to, { class: "cm-formatting cm-formatting-header" });
            } else if (node.from === doc.lineAt(node.from).from) {
              hideMarkerAndSpace(node.from, node.to);
            } else {
              const spaceBefore = doc.sliceString(node.from - 1, node.from) === " ";
              hide(spaceBefore ? node.from - 1 : node.from, node.to);
            }
            break;
          }

          case "Highlight":
            mark(node.from, node.to, { class: "cm-highlight" });
            break;

          case "Escape":
            // \* shows as *, except while editing the line.
            if (!editing(node.from, node.to)) hide(node.from, node.from + 1);
            break;

          case "LinkReference":
            lineClass(node.from, "cm-link-definition");
            return false;

          case "EmphasisMark":
          case "HighlightMark":
          case "StrikethroughMark":
            if (editing((parent ?? node).from, (parent ?? node).to)) formatting(node.from, node.to);
            else hide(node.from, node.to);
            break;

          case "InlineCode":
            mark(node.from, node.to, { class: "cm-inline-code" });
            break;

          case "CodeMark":
            if (parent?.name === "InlineCode") {
              if (editing(parent.from, parent.to)) formatting(node.from, node.to);
              else hide(node.from, node.to);
            }
            break;

          case "Link": {
            const marks = [];
            let url = null;
            let label = null;
            for (let child = node.node.firstChild; child; child = child.nextSibling) {
              if (child.name === "LinkMark") marks.push(child);
              else if (child.name === "URL") url = child;
              else if (child.name === "LinkLabel") label = child;
            }
            if (marks.length >= 2) {
              const textFrom = marks[0].to;
              const textTo = marks[1].from;
              let href = url ? doc.sliceString(url.from, url.to) : "";
              if (!url) {
                // [text][ref], [text][] or [ref]: look up the definition.
                const labelText = label ? doc.sliceString(label.from + 1, label.to - 1) : "";
                const key = (labelText || doc.sliceString(textFrom, textTo)).trim().toLowerCase();
                href = linkDefinitions().get(key) ?? "";
                if (!href) break; // not a link after all, just brackets
              }
              mark(textFrom, textTo, { class: "cm-md-link", attributes: { "data-href": href } });
              if (!editing(node.from, node.to)) {
                hide(node.from, textFrom);
                hide(textTo, node.to);
                return false;
              }
            }
            break;
          }

          case "URL":
            if (parent?.name !== "Link" && parent?.name !== "Image") {
              mark(node.from, node.to, {
                class: "cm-md-link",
                attributes: { "data-href": doc.sliceString(node.from, node.to) },
              });
            }
            break;

          case "Image":
            // Rendered below the line by images.js.
            if (!isActive(node.from)) hideMedia(node.from, node.to);
            return false;

          case "WikiLink": {
            const isEmbed = doc.sliceString(node.from - 1, node.from) === "!";
            const inner = doc.sliceString(node.from + 2, node.to - 2);
            // Only hide what images.js / embeds.js will actually render (same parsers).
            const isImage = isImageEmbed(inner) || isMediaEmbed(inner); // images.js / media.js
            const isNoteEmbed = isEmbed && !isImage && state.facet(embedDepth) === 0 && parseEmbed(inner) !== null;
            if (isEmbed && (isImage || isNoteEmbed)) {
              // Rendered below the line by images.js / embeds.js.
              if (!isActive(node.from)) hideMedia(node.from - 1, node.to);
              else mark(node.from - 1, node.to, { class: "cm-formatting" });
              return false;
            }
            const pipe = inner.indexOf("|");
            const target = (pipe >= 0 ? inner.slice(0, pipe) : inner).trim();
            const lineActive = editing(node.from, node.to);
            let textFrom = pipe >= 0 && !lineActive ? node.from + 3 + pipe : node.from + 2;
            // [[#Heading]] in the same note reads as "Heading".
            if (pipe < 0 && !lineActive && inner.startsWith("#")) textFrom += inner.startsWith("#^") ? 2 : 1;
            const linkClass = isKnownNoteTarget(target) ? "cm-wikilink" : "cm-wikilink cm-wikilink-unresolved";
            mark(textFrom, node.to - 2, { class: linkClass, attributes: { "data-target": target } });
            if (lineActive) {
              formatting(node.from, node.from + 2);
              formatting(node.to - 2, node.to);
            } else {
              hide(node.from, textFrom);
              hide(node.to - 2, node.to);
            }
            return false;
          }

          case "Tag":
            mark(node.from, node.to, {
              class: "cm-tag",
              attributes: { "data-tag": doc.sliceString(node.from + 1, node.to) },
            });
            break;

          case "ListMark": {
            if (isActive(node.from)) break;
            // "- [-] text" and friends are drawn as checkboxes below, not bullets.
            if (/^\s*([-*+]|\d+[.)]) \[[^\]xX ]\](?= |$)/.test(doc.lineAt(node.from).text)) break;
            const isTask = node.node.nextSibling?.name === "Task";
            if (isTask) hideMarkerAndSpace(node.from, node.to);
            else if (parent?.parent?.name === "BulletList") {
              replaceWith(node.from, node.to, bullets[listLevel(parent) % bullets.length]);
            }
            break;
          }

          case "ListItem": {
            const item = node.node;
            const markNode = item.getChild("ListMark");
            if (!markNode) break;
            const level = listLevel(item);
            const line = doc.lineAt(markNode.from);
            const isTask = item.getChild("Task") !== null
              || /^\s*([-*+]|\d+[.)]) \[[^\]]\](?= |$)/.test(line.text);
            const indent = `${(level * LIST_INDENT_EM).toFixed(2)}em`;
            const markerWidth = listMarkerWidth(doc.sliceString(markNode.from, markNode.to), isTask);
            const hang = `calc(${indent} + ${markerWidth})`;
            // While editing, the raw "- " / "- [ ] " takes exactly the room its bullet or
            // checkbox did, spilling into the margin, so the item's text doesn't move.
            // (The space after it stays outside, in the text's own font, as it is beside the widget.)
            const raw = isActive(markNode.from) && /^[-*+](?: \[[^\]]\])?/.exec(doc.sliceString(markNode.from, line.to));
            if (raw) {
              const widgetWidth = isTask ? "24px" : "0.9em"; // checkbox + margin, or the bullet glyph
              mark(markNode.from, markNode.from + raw[0].length, {
                class: "cm-list-marker-raw",
                attributes: { style: `margin-left: calc(${widgetWidth} - ${raw[0].length}ch)` },
              });
            }
            // Leading whitespace becomes exactly `level` steps wide; it stays editable text.
            if (markNode.from > line.from && /^[ \t]*$/.test(doc.sliceString(line.from, markNode.from))) {
              mark(line.from, markNode.from, { class: "cm-list-indent", attributes: { style: `width: ${indent}` } });
            }
            decorations.push(
              Decoration.line({ class: "cm-list-line", attributes: { style: `--hc-hang: ${hang}; padding-left: var(--hc-hang); text-indent: calc(-1 * var(--hc-hang))` } }).range(line.from),
            );
            // Continuation lines of this item (not its nested items) line up with its text.
            const visibleLast = doc.lineAt(to).number;
            const lastLine = Math.min(doc.lineAt(Math.max(item.from, item.to - 1)).number, visibleLast);
            for (let n = line.number + 1; n <= lastLine; n++) {
              const next = doc.line(n);
              const offset = next.text.search(/\S/);
              if (offset < 0) continue;
              let owner = syntaxTree(state).resolveInner(next.from + offset, 1);
              while (owner && owner.name !== "ListItem") owner = owner.parent;
              if (!owner || owner.from !== item.from) continue;
              if (offset > 0) mark(next.from, next.from + offset, { class: "cm-list-indent", attributes: { style: "width: 0" } });
              decorations.push(Decoration.line({ class: "cm-list-line", attributes: { style: `--hc-hang: ${hang}; padding-left: var(--hc-hang)` } }).range(next.from));
            }
            break;
          }

          case "TaskMarker": {
            const marker = doc.sliceString(node.from + 1, node.from + 2);
            const isChecked = marker !== " ";
            lineClass(node.from, "cm-task-line");
            if (!isActive(node.from)) replaceWith(node.from, node.to, new CheckboxWidget(marker, justToggled(node.from)));
            if (isChecked) {
              const lineEnd = doc.lineAt(node.from).to;
              mark(node.to, lineEnd, { class: "cm-task-done" });
            }
            break;
          }

          case "Blockquote": {
            if (parent?.name === "Blockquote") break;
            const firstLine = doc.lineAt(node.from);
            const callout = /^\s*>\s*\[!([\w-]+)\][+-]?\s*(.*)$/.exec(firstLine.text);
            if (callout) {
              const type = callout[1].toLowerCase();
              const family = CALLOUT_FAMILIES[type] ?? "blue";
              blockLines(node.from, node.to, "cm-callout");
              // The colour family applies to every line of the callout.
              for (let n = firstLine.number; n <= doc.lineAt(node.to).number; n++) {
                decorations.push(Decoration.line({ class: `cm-callout-${family}` }).range(doc.line(n).from));
              }
              const fold = foldStatus(state, firstLine.from);
              if (fold?.folded) lineClass(firstLine.from, "cm-callout-last");
              if (!isActive(node.from)) {
                const start = firstLine.from + firstLine.text.indexOf("[!");
                const end = firstLine.from + firstLine.text.indexOf("]", start - firstLine.from) + 1;
                const afterType = firstLine.text.slice(end - firstLine.from);
                const markerEnd = end + (/^[+-]/.test(afterType) ? 1 : 0);
                const hasCustomTitle = afterType.replace(/^[+-]/, "").trim().length > 0;
                const titleFrom = Math.min(markerEnd + (hasCustomTitle ? 1 : 0), firstLine.to);
                const foldInfo = fold ? { header: firstLine.from, folded: fold.folded } : null;
                replaceWith(start, titleFrom, new CalloutTitleWidget(type, !hasCustomTitle, foldInfo));
                if (hasCustomTitle) mark(titleFrom, firstLine.to, { class: "cm-callout-title-text" });
              }
            } else {
              blockLines(node.from, node.to, "cm-blockquote");
            }
            break;
          }

          case "QuoteMark":
            if (isActive(node.from)) formatting(node.from, node.to);
            else hideMarkerAndSpace(node.from, node.to);
            break;

          case "FencedCode":
          case "CodeBlock": {
            blockLines(node.from, node.to, "cm-codeblock");
            if (name === "FencedCode") {
              const first = doc.lineAt(node.from);
              const last = doc.lineAt(node.to);
              const blockActive = anyLineActive(node.from, node.to);
              if (!blockActive) {
                // The label and Copy button replace the ```lang line's text.
                lineClass(first.from, "cm-codeblock-fence");
                hide(first.from, first.to);
                if (last.number !== first.number && /^\s*(```|~~~)/.test(last.text)) {
                  lineClass(last.from, "cm-codeblock-fence cm-codeblock-closing-fence");
                  hide(last.from, last.to);
                }
              }
            }
            return false;
          }

          case "HorizontalRule":
            if (isActive(node.from)) formatting(node.from, node.to);
            else replaceWith(node.from, node.to, rule);
            break;

          case "Frontmatter":
            blockLines(node.from, node.to, "cm-frontmatter");
            return false;

          case "Table":
            blockLines(node.from, node.to, "cm-table");
            break;

          case "HTMLTag":
            htmlTags.push({ from: node.from, to: node.to, text: doc.sliceString(node.from, node.to), group: parent?.from ?? 0 });
            break;
        }
      },
    });

    // Inline HTML with attributes or beyond the plain tags below (html.js):
    // <span style>, <a href>, <abbr title>, <img>, … Tags hide, content is styled.
    for (const tag of pairInlineTags(htmlTags.splice(0))) {
      if (tag.type === "void") {
        if (isActive(tag.from)) formatting(tag.from, tag.to);
        else replaceWith(tag.from, tag.to, inlineImage(tag.attrs));
        continue;
      }
      if (tag.type === "element") {
        // <video …></video> written in a paragraph: drawn whole.
        // (Plugins can't replace line breaks, so only when it's on one line.)
        const oneLine = doc.lineAt(tag.openFrom).number === doc.lineAt(tag.closeTo).number;
        if (oneLine && !anyLineActive(tag.openFrom, tag.closeTo)) replaceWith(tag.openFrom, tag.closeTo, inlineElement(doc.sliceString(tag.openFrom, tag.closeTo)));
        continue;
      }
      const spec = inlineMark(tag.name, tag.attrs);
      if (spec) mark(tag.openTo, tag.closeFrom, spec);
      if (anyLineActive(tag.openFrom, tag.closeTo)) {
        formatting(tag.openFrom, tag.openTo);
        formatting(tag.closeFrom, tag.closeTo);
      } else {
        hide(tag.openFrom, tag.openTo);
        hide(tag.closeFrom, tag.closeTo);
      }
    }

    // Line-based syntax the markdown parser doesn't know about.
    for (let pos = from; pos <= to; ) {
      const line = doc.lineAt(pos);
      pos = line.to + 1;
      if (!line.text || inCode(line.from)) continue;
      const lineActive = active.has(line.number);
      const text = line.text;

      // Footnote definition: [^1]: text
      const definition = /^\[\^([^\]]+)\]:\s?/.exec(text);
      if (definition) {
        lineClass(line.from, line.number === firstFootnoteLine() ? "cm-footnote-def cm-footnotes-start" : "cm-footnote-def");
        if (!lineActive) replaceWith(line.from, line.from + definition[0].length, new FootnoteDefWidget(footnoteNumber(definition[1]), definition[1]));
      }
      // Footnote references: text[^1]
      for (const match of text.matchAll(/\[\^([^\]\s]+)\](?!:)/g)) {
        const start = line.from + match.index;
        if (inCode(start)) continue;
        if (lineActive) formatting(start, start + match[0].length);
        else replaceWith(start, start + match[0].length, new FootnoteRefWidget(footnoteNumber(match[1]), match[1]));
      }
      // Block id: text ^my-block
      const blockId = /\s\^([A-Za-z0-9-]+)\s*$/.exec(text);
      if (blockId && !definition) {
        const start = line.from + blockId.index;
        if (lineActive) mark(start + 1, line.to, { class: "cm-block-id" });
        else hide(start, line.to);
      }
      // Extra checkbox states: - [-] cancelled, - [/] partial, - [>] …
      const task = /^(\s*)([-*+]|\d+[.)]) \[([^\]xX ])\](?= |$)/.exec(text);
      if (task) {
        const markerFrom = line.from + task[1].length;
        const boxFrom = markerFrom + task[2].length + 1;
        lineClass(line.from, "cm-task-line");
        if (!lineActive) {
          hide(markerFrom, boxFrom);
          replaceWith(boxFrom, boxFrom + 3, new CheckboxWidget(task[3]));
        }
        if (task[3] === "-") mark(boxFrom + 3, line.to, { class: "cm-task-done" });
      }
      // Inline HTML: <kbd>⌘K</kbd>, <mark>, <sup>, <sub>, <u>, …, and <br>
      for (const match of text.matchAll(/<(kbd|mark|sup|sub|u|b|i|s|small|ins|del)>(.+?)<\/\1>/gi)) {
        const start = line.from + match.index;
        if (inCode(start)) continue;
        const tag = match[1].toLowerCase();
        const openEnd = start + tag.length + 2;
        const closeStart = start + match[0].length - tag.length - 3;
        mark(openEnd, closeStart, { class: `cm-html-${tag}` });
        if (lineActive) {
          formatting(start, openEnd);
          formatting(closeStart, start + match[0].length);
        } else {
          hide(start, openEnd);
          hide(closeStart, start + match[0].length);
        }
      }
      for (const match of text.matchAll(/<br\s*\/?>/gi)) {
        const start = line.from + match.index;
        if (lineActive) formatting(start, start + match[0].length);
        else replaceWith(start, start + match[0].length, new BreakWidget());
      }
      // <details> / <summary> / </details>: a foldable block with a title.
      if (/^\s*<\/?details(\s[^>]*)?>\s*$/i.test(text)) {
        if (lineActive) formatting(line.from, line.to);
        else {
          hide(line.from, line.to);
          lineClass(line.from, "cm-collapsed-line");
        }
      } else {
        const summary = /^(\s*(?:<details(?:\s[^>]*)?>\s*)?)<summary>(.*?)<\/summary>\s*$/i.exec(text);
        if (summary) {
          const fold = foldStatus(state, line.from);
          if (lineActive) formatting(line.from, line.to);
          else replaceWith(line.from, line.to, new FoldChevronWidget(line.from, fold?.folded ?? false, summary[2].replace(/<[^>]+>/g, "")));
        }
      }
    }
  }

  const collapsed = new Set();
  for (const [number, ranges] of mediaRanges) {
    const line = doc.line(number);
    let rest = line.text;
    for (const [from, to] of ranges.sort((a, b) => b[0] - a[0])) rest = rest.slice(0, from) + rest.slice(to);
    if (!rest.trim()) {
      lineClass(line.from, "cm-media-source");
      collapsed.add(number);
    }
  }
  collapsedLines.set(view, collapsed);

  return Decoration.set(decorations, true);
}

// ---------- Plugin ----------

// The checkbox just clicked, so its redrawn widget can play the tick (not every checked box on load).
let lastToggle = { pos: -1, at: 0 };
const justToggled = (pos) => lastToggle.pos === pos && Date.now() - lastToggle.at < 500;

export function toggleCheckboxAt(view, pos) {
  const marker = view.state.doc.sliceString(pos, pos + 3);
  if (!/^\[.\]$/.test(marker)) return false;
  lastToggle = { pos, at: Date.now() };
  view.dispatch({
    changes: { from: pos + 1, to: pos + 2, insert: toggledTaskStatus(marker[1]) },
    userEvent: "input.toggle",
  });
  return true;
}

export function livePreview({ onOpenLink, onOpenURL, onOpenTag }) {
  return [collapsedLineKeys, revealSpansField, ViewPlugin.fromClass(
    class {
      constructor(view) {
        this.decorations = buildDecorations(view);
      }
      update(update) {
        if (
          update.docChanged ||
          update.startState.field(revealSpansField, false) !== update.state.field(revealSpansField, false) ||
          update.viewportChanged ||
          update.selectionSet ||
          update.focusChanged ||
          syntaxTree(update.startState) !== syntaxTree(update.state)
        ) {
          this.decorations = buildDecorations(update.view);
        }
      }
    },
    {
      decorations: (plugin) => plugin.decorations,
      eventHandlers: {
        mousedown(event, view) {
          if (event.button !== 0 || !(event.target instanceof Element)) return false;

          // Task list checkboxes (property checkboxes are handled in properties.js).
          const box = event.target.closest(".cm-task-checkbox:not(.cm-property-checkbox)");
          if (box) {
            event.preventDefault();
            // Embeds are read-only views of another note: don't fake a change.
            // (Reading view is read-only too, but ticking tasks there is fine.)
            if (view.state.facet(embedDepth) > 0) return true;
            return toggleCheckboxAt(view, view.posAtDOM(box));
          }

          // Footnotes: jump between the reference and its text.
          const footnote = event.target.closest("[data-footnote], [data-footnote-back]");
          if (footnote) {
            event.preventDefault();
            const label = footnote.dataset.footnote ?? footnote.dataset.footnoteBack;
            const escaped = label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
            const pattern = footnote.dataset.footnote
              ? new RegExp(`^\\[\\^${escaped}\\]:`, "m")
              : new RegExp(`\\[\\^${escaped}\\](?!:)`);
            const match = pattern.exec(view.state.doc.toString());
            if (match) {
              view.focus();
              view.dispatch({ selection: { anchor: match.index + match[0].length }, scrollIntoView: true });
            }
            return true;
          }

          const tag = event.target.closest(".cm-tag");
          if (tag) {
            const pos = view.posAtDOM(tag);
            const lineIsRaw = activeLines(view).has(view.state.doc.lineAt(pos).number);
            if (modKey(event) || !lineIsRaw) {
              event.preventDefault();
              onOpenTag(tag.dataset.tag);
              return true;
            }
          }

          const link = event.target.closest(".cm-wikilink, .cm-md-link");
          if (link) {
            const pos = view.posAtDOM(link);
            const lineIsRaw = activeLines(view).has(view.state.doc.lineAt(pos).number);
            if (modKey(event) || !lineIsRaw) {
              event.preventDefault();
              if (link.classList.contains("cm-wikilink")) onOpenLink(link.dataset.target, modKey(event));
              else if (link.dataset.href) onOpenURL(link.dataset.href);
              return true;
            }
          }
          return false;
        },
      },
    },
  )];
}
