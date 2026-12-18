// Floating selection toolbar (bubble menu) for Live Preview: appears above a
// non-empty inline text selection with Turn Into block switcher, quick inline
// formatting (Bold, Italic, Strikethrough, Code, Highlight, Link, Wikilink),
// and Clear Formatting. Suppressed while dragging with the mouse, inside
// code/frontmatter/tables, or in Reading/Source modes.
import { StateEffect, StateField } from "@codemirror/state";
import { EditorView, showTooltip } from "@codemirror/view";
import { syntaxTree } from "@codemirror/language";
import {
  clearFormatting,
  insertCallout,
  insertLink,
  setHeading,
  toggleBold,
  toggleBulletList,
  toggleCode,
  toggleHighlight,
  toggleItalic,
  toggleQuote,
  toggleStrikethrough,
  toggleTask,
} from "./commands.js";

const setDragging = StateEffect.define();

const SVG = 'width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"';
const CHEVRON_SVG = '<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="6 9 12 15 18 9"/></svg>';

function toggleWikilink(view) {
  const { state } = view;
  const { from, to } = state.selection.main;
  if (from === to) return false;
  const selected = state.doc.sliceString(from, to);
  const before = state.doc.sliceString(Math.max(0, from - 2), from);
  const after = state.doc.sliceString(to, Math.min(state.doc.length, to + 2));
  if (before === "[[" && after === "]]") {
    view.dispatch({
      changes: [
        { from: from - 2, to: from, insert: "" },
        { from: to, to: to + 2, insert: "" },
      ],
      selection: { anchor: from - 2, head: to - 2 },
      userEvent: "input.format",
    });
    return true;
  }
  if (selected.startsWith("[[") && selected.endsWith("]]") && selected.length > 4) {
    view.dispatch({
      changes: { from, to, insert: selected.slice(2, -2) },
      selection: { anchor: from, head: to - 4 },
      userEvent: "input.format",
    });
    return true;
  }
  view.dispatch({
    changes: { from, to, insert: `[[${selected}]]` },
    selection: { anchor: from + 2, head: to + 2 },
    userEvent: "input.format",
  });
  return true;
}

function isWrapped(state, from, to, marker) {
  const len = marker.length;
  const text = state.doc.sliceString(from, to);
  if (text.startsWith(marker) && text.endsWith(marker) && text.length >= len * 2) return true;
  return state.doc.sliceString(Math.max(0, from - len), from) === marker && state.doc.sliceString(to, Math.min(state.doc.length, to + len)) === marker;
}

function currentBlockBadge(state) {
  const text = state.doc.lineAt(state.selection.main.from).text;
  const h = /^\s{0,3}(#{1,6})\s/.exec(text);
  if (h) return `H${h[1].length}`;
  if (/^\s*[-*+]\s+\[[^\]]\]/.test(text)) return "☑";
  if (/^\s*[-*+]\s+/.test(text)) return "•";
  if (/^\s*\d+[.)]\s+/.test(text)) return "1.";
  if (/^\s*>\s*\[!/.test(text)) return "!";
  if (/^\s*>/.test(text)) return "“";
  return "¶";
}

const TURN_INTO = [
  { id: "heading0", label: "Paragraph", prefix: "¶", run: setHeading(0) },
  { id: "heading1", label: "Heading 1", prefix: "#", run: setHeading(1) },
  { id: "heading2", label: "Heading 2", prefix: "##", run: setHeading(2) },
  { id: "heading3", label: "Heading 3", prefix: "###", run: setHeading(3) },
  null,
  { id: "bulletList", label: "Bulleted list", prefix: "•", run: toggleBulletList },
  { id: "task", label: "Checklist", prefix: "☑", run: toggleTask },
  { id: "quote", label: "Quote", prefix: ">", run: toggleQuote },
  { id: "callout", label: "Callout", prefix: "[!]", run: (v) => insertCallout(v, "note", false) },
];

const ITEMS = [
  {
    id: "bold",
    label: "Bold",
    marker: "**",
    run: toggleBold,
    icon: `<svg ${SVG}><path d="M6 4h8a4 4 0 0 1 4 4 4 4 0 0 1-4 4H6z"/><path d="M6 12h9a4 4 0 0 1 4 4 4 4 0 0 1-4 4H6z"/></svg>`,
  },
  {
    id: "italic",
    label: "Italic",
    marker: "*",
    run: toggleItalic,
    icon: `<svg ${SVG}><line x1="19" x2="10" y1="4" y2="4"/><line x1="14" x2="5" y1="20" y2="20"/><line x1="15" x2="9" y1="4" y2="20"/></svg>`,
  },
  {
    id: "strikethrough",
    label: "Strikethrough",
    marker: "~~",
    run: toggleStrikethrough,
    icon: `<svg ${SVG}><path d="M16 4H9a3 3 0 0 0-2.83 4"/><path d="M14 12a4 4 0 0 1 0 8H6"/><line x1="4" x2="20" y1="12" y2="12"/></svg>`,
  },
  {
    id: "code",
    label: "Inline code",
    marker: "`",
    run: toggleCode,
    icon: `<svg ${SVG}><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>`,
  },
  {
    id: "highlight",
    label: "Highlight",
    marker: "==",
    run: toggleHighlight,
    icon: `<svg ${SVG}><path d="m9 11-6 6v3h9l3-3"/><path d="m22 12-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4"/></svg>`,
  },
  null,
  {
    id: "link",
    label: "Link",
    run: insertLink,
    icon: `<svg ${SVG}><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/></svg>`,
  },
  {
    id: "wikilink",
    label: "Note link ([[…]])",
    marker: "[[",
    run: toggleWikilink,
    icon: `<svg ${SVG}><path d="M8 4H5v16h3"/><path d="M16 4h3v16h-3"/></svg>`,
  },
  null,
  {
    id: "clearFormatting",
    label: "Clear formatting",
    run: clearFormatting,
    icon: `<svg ${SVG}><path d="M4 7V4h16v3"/><path d="M5 20h6"/><path d="M13 4 8 20"/><path d="m15 15 5 5"/><path d="m20 15-5 5"/></svg>`,
  },
];

function inExcludedBlock(state, pos) {
  for (let node = syntaxTree(state).resolveInner(pos, -1); node; node = node.parent) {
    if (/^(FencedCode|CodeBlock|Frontmatter|Table|HTMLBlock|CommentBlock)$/.test(node.name)) return true;
  }
  return false;
}

function buildTooltip(state, dragging) {
  if (dragging || !state.facet(EditorView.editable) || state.selection.ranges.length !== 1) return null;
  const { from, to } = state.selection.main;
  if (from === to || to - from > 400) return null;
  const text = state.doc.sliceString(from, to);
  if (!text.trim()) return null;
  const firstLine = state.doc.lineAt(from).number;
  const lastLine = state.doc.lineAt(to).number;
  if (lastLine - firstLine > 2) return null;
  if (inExcludedBlock(state, from) || inExcludedBlock(state, to)) return null;

  return {
    pos: from,
    end: to,
    above: true,
    strictSide: false,
    arrow: false,
    create(view) {
      const dom = document.createElement("div");
      dom.className = "cm-selection-toolbar";
      dom.setAttribute("role", "toolbar");
      dom.setAttribute("aria-label", "Text formatting");

      // Turn-into dropdown button + menu
      const turnWrap = document.createElement("div");
      turnWrap.className = "cm-selection-toolbar-turn-wrap";
      const turnBtn = document.createElement("button");
      turnBtn.type = "button";
      turnBtn.className = "cm-selection-toolbar-turn";
      turnBtn.title = "Turn into…";
      turnBtn.setAttribute("aria-label", "Turn into");
      turnBtn.setAttribute("aria-haspopup", "menu");
      turnBtn.setAttribute("aria-expanded", "false");
      const turnLabel = document.createElement("span");
      turnLabel.className = "cm-selection-toolbar-turn-label";
      turnBtn.append(turnLabel);
      turnBtn.insertAdjacentHTML("beforeend", CHEVRON_SVG);

      const menuEl = document.createElement("div");
      menuEl.className = "cm-selection-toolbar-menu";
      menuEl.setAttribute("role", "menu");
      menuEl.hidden = true;

      for (const entry of TURN_INTO) {
        if (!entry) {
          const sep = document.createElement("div");
          sep.className = "cm-selection-toolbar-menu-sep";
          menuEl.appendChild(sep);
          continue;
        }
        const mbtn = document.createElement("button");
        mbtn.type = "button";
        mbtn.className = "cm-selection-toolbar-menu-item";
        mbtn.setAttribute("role", "menuitem");
        const pre = document.createElement("span");
        pre.className = "cm-selection-toolbar-menu-prefix";
        pre.textContent = entry.prefix;
        const lbl = document.createElement("span");
        lbl.textContent = entry.label;
        mbtn.append(pre, lbl);
        mbtn.addEventListener("mousedown", (event) => {
          event.preventDefault();
          event.stopPropagation();
          menuEl.hidden = true;
          turnBtn.setAttribute("aria-expanded", "false");
          entry.run(view);
          view.focus();
        });
        menuEl.appendChild(mbtn);
      }

      turnBtn.addEventListener("mousedown", (event) => {
        event.preventDefault();
        event.stopPropagation();
        const open = menuEl.hidden;
        menuEl.hidden = !open;
        turnBtn.setAttribute("aria-expanded", String(open));
      });

      turnWrap.append(turnBtn, menuEl);
      dom.appendChild(turnWrap);

      const firstSep = document.createElement("span");
      firstSep.className = "cm-selection-toolbar-sep";
      dom.appendChild(firstSep);

      const buttons = new Map();
      for (const item of ITEMS) {
        if (!item) {
          const sep = document.createElement("span");
          sep.className = "cm-selection-toolbar-sep";
          dom.appendChild(sep);
          continue;
        }
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cm-selection-toolbar-btn";
        btn.title = item.label;
        btn.setAttribute("aria-label", item.label);
        btn.innerHTML = item.icon;
        btn.addEventListener("mousedown", (event) => {
          event.preventDefault();
          event.stopPropagation();
          menuEl.hidden = true;
          turnBtn.setAttribute("aria-expanded", "false");
          item.run(view);
          view.focus();
        });
        buttons.set(item.id, { btn, item });
        dom.appendChild(btn);
      }

      const syncActive = (st) => {
        turnLabel.textContent = currentBlockBadge(st);
        const range = st.selection.main;
        for (const { btn, item } of buttons.values()) {
          if (!item.marker) continue;
          const active = item.marker === "[["
            ? isWrapped(st, range.from, range.to, "[[") || (st.doc.sliceString(Math.max(0, range.from - 2), range.from) === "[[" && st.doc.sliceString(range.to, Math.min(st.doc.length, range.to + 2)) === "]]")
            : item.marker === "*"
              ? isWrapped(st, range.from, range.to, "*") && !isWrapped(st, range.from, range.to, "**")
              : isWrapped(st, range.from, range.to, item.marker);
          btn.classList.toggle("is-active", active);
        }
      };
      syncActive(view.state);
      return {
        dom,
        offset: { x: 0, y: 8 },
        update(update) {
          if (update.selectionSet || update.docChanged) {
            menuEl.hidden = true;
            turnBtn.setAttribute("aria-expanded", "false");
            syncActive(update.state);
          }
        },
      };
    },
  };
}

const toolbarField = StateField.define({
  create() {
    return { dragging: false, tooltip: null };
  },
  update(value, tr) {
    let dragging = value.dragging;
    let dragChanged = false;
    for (const effect of tr.effects) {
      if (effect.is(setDragging)) {
        if (dragging !== effect.value) {
          dragging = effect.value;
          dragChanged = true;
        }
      }
    }
    if (!tr.selection && !tr.docChanged && !dragChanged) return value;
    return { dragging, tooltip: buildTooltip(tr.state, dragging) };
  },
  provide: (field) => showTooltip.from(field, (value) => value.tooltip),
});

const pointerTracking = EditorView.domEventHandlers({
  mousedown(event, view) {
    if (event.button !== 0) return;
    if (event.target instanceof Element && event.target.closest(".cm-selection-toolbar")) return;
    view.dispatch({ effects: setDragging.of(true) });
    const up = () => {
      window.removeEventListener("mouseup", up, true);
      if (view.dom.isConnected) view.dispatch({ effects: setDragging.of(false) });
    };
    window.addEventListener("mouseup", up, true);
  },
});

export const selectionToolbar = [toolbarField, pointerTracking];
