// The slash menu: "/" at the start of a line offers the blocks you can insert,
// filtered as you type ("/tab" → Table). Choosing one replaces the "/query".
import { snippet } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";

let handlers = { insertTemplate: null };

/** Actions the menu hands to the app (Insert Template… opens its picker). */
export function setSlashHandlers(next) {
  handlers = { ...handlers, ...next };
}

const today = () => {
  const d = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};

const SVG = 'width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"';

const ICONS = {
  h1: `<svg ${SVG}><path d="M4 12h8"/><path d="M4 18V6"/><path d="M12 18V6"/><path d="m17 12 3-2v8"/></svg>`,
  h2: `<svg ${SVG}><path d="M4 12h8"/><path d="M4 18V6"/><path d="M12 18V6"/><path d="M21 18h-4c0-4 4-3 4-6 0-1.5-2-2.5-4-1"/></svg>`,
  h3: `<svg ${SVG}><path d="M4 12h8"/><path d="M4 18V6"/><path d="M12 18V6"/><path d="M17.5 10.5c1.7-1 3.5 0 3.5 1.5a2 2 0 0 1-2 2"/><path d="M17 17.5c2 1.5 4 .3 4-1.5a2 2 0 0 0-2-2"/></svg>`,
  bullet: `<svg ${SVG}><line x1="8" x2="21" y1="6" y2="6"/><line x1="8" x2="21" y1="12" y2="12"/><line x1="8" x2="21" y1="18" y2="18"/><line x1="3" x2="3.01" y1="6" y2="6"/><line x1="3" x2="3.01" y1="12" y2="12"/><line x1="3" x2="3.01" y1="18" y2="18"/></svg>`,
  numbered: `<svg ${SVG}><line x1="10" x2="21" y1="6" y2="6"/><line x1="10" x2="21" y1="12" y2="12"/><line x1="10" x2="21" y1="18" y2="18"/><path d="M4 6h1v4"/><path d="M4 10h2"/><path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1"/></svg>`,
  task: `<svg ${SVG}><rect width="18" height="18" x="3" y="3" rx="3"/><path d="m9 12 2 2 4-4"/></svg>`,
  quote: `<svg ${SVG}><path d="M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z"/><path d="M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h.75c0 2.25.25 4-2.75 4v3c0 1 0 1 1 1z"/></svg>`,
  note: `<svg ${SVG}><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>`,
  tip: `<svg ${SVG}><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z"/></svg>`,
  warning: `<svg ${SVG}><path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3Z"/><path d="M12 9v4"/><path d="M12 17h.01"/></svg>`,
  danger: `<svg ${SVG}><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>`,
  question: `<svg ${SVG}><circle cx="12" cy="12" r="10"/><path d="M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3"/><path d="M12 17h.01"/></svg>`,
  table: `<svg ${SVG}><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M3 15h18"/><path d="M9 3v18"/></svg>`,
  code: `<svg ${SVG}><polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/></svg>`,
  math: `<svg ${SVG}><path d="M18 4H6l6 8-6 8h12"/></svg>`,
  mermaid: `<svg ${SVG}><rect width="6" height="6" x="3" y="9" rx="1"/><rect width="6" height="6" x="15" y="4" rx="1"/><rect width="6" height="6" x="15" y="14" rx="1"/><path d="M9 12h3v-5h3"/><path d="M12 12v5h3"/></svg>`,
  details: `<svg ${SVG}><polyline points="9 18 15 12 9 6"/></svg>`,
  divider: `<svg ${SVG}><line x1="3" x2="21" y1="12" y2="12"/></svg>`,
  toc: `<svg ${SVG}><path d="M4 6h16"/><path d="M4 12h10"/><path d="M4 18h14"/></svg>`,
  query: `<svg ${SVG}><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>`,
  base: `<svg ${SVG}><rect width="18" height="18" x="3" y="3" rx="2"/><path d="M3 9h18"/><path d="M9 9v12"/></svg>`,
  date: `<svg ${SVG}><rect width="18" height="18" x="3" y="4" rx="2"/><line x1="16" x2="16" y1="2" y2="6"/><line x1="8" x2="8" y1="2" y2="6"/><line x1="3" x2="21" y1="10" y2="10"/></svg>`,
  template: `<svg ${SVG}><path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><polyline points="14 2 14 8 20 8"/><line x1="9" x2="15" y1="15" y2="15"/></svg>`,
};

const callout = (type, title) => ({ label: `${title} callout`, detail: `> [!${type}]`, section: "Callouts", icon: ICONS[type] ?? ICONS.note, template: `> [!${type}] \${}\n> ` });

/** Every item: `template` is a snippet (${} marks fields, Tab moves between them), or `run` does something else. */
export const SLASH_ITEMS = [
  { label: "Heading 1", detail: "Ctrl+Alt+1", section: "Text", icon: ICONS.h1, template: "# ${}" },
  { label: "Heading 2", detail: "Ctrl+Alt+2", section: "Text", icon: ICONS.h2, template: "## ${}" },
  { label: "Heading 3", detail: "Ctrl+Alt+3", section: "Text", icon: ICONS.h3, template: "### ${}" },
  { label: "Bullet list", detail: "- ", section: "Text", icon: ICONS.bullet, template: "- ${}" },
  { label: "Numbered list", detail: "1. ", section: "Text", icon: ICONS.numbered, template: "1. ${}" },
  { label: "Task list", detail: "Ctrl+L", section: "Text", icon: ICONS.task, template: "- [ ] ${}" },
  { label: "Quote", detail: "> ", section: "Text", icon: ICONS.quote, template: "> ${}" },
  callout("note", "Note"),
  callout("tip", "Tip"),
  callout("warning", "Warning"),
  callout("danger", "Danger"),
  callout("question", "Question"),
  { label: "Table", detail: "3 × 2", section: "Blocks", icon: ICONS.table, template: "| ${Column} | ${Column} | ${Column} |\n| --- | --- | --- |\n| ${} |  |  |\n|  |  |  |" },
  { label: "Code block", detail: "```", section: "Blocks", icon: ICONS.code, template: "```${language}\n${}\n```" },
  { label: "Math block", detail: "$$", section: "Blocks", icon: ICONS.math, template: "$$\n${}\n$$" },
  { label: "Mermaid diagram", detail: "```mermaid", section: "Blocks", icon: ICONS.mermaid, template: "```mermaid\nflowchart LR\n  ${A} --> ${B}\n```" },
  { label: "Query block", detail: "```query", section: "Blocks", icon: ICONS.query, template: "```query\n${tag:project}\n```" },
  { label: "Base view", detail: "```base", section: "Blocks", icon: ICONS.base, template: "```base\nfilter: ${tag:project}\nviews:\n  - type: table\n    name: Notes\n```" },
  { label: "Collapsible section", detail: "<details>", section: "Blocks", icon: ICONS.details, template: "<details>\n<summary>${Summary}</summary>\n\n${}\n\n</details>" },
  { label: "Divider", detail: "---", section: "Blocks", icon: ICONS.divider, template: "---\n${}" },
  { label: "Table of contents", detail: "[TOC]", section: "Blocks", icon: ICONS.toc, template: "[TOC]\n${}" },
  { label: "Today's date", detail: "YYYY-MM-DD", section: "Insert", icon: ICONS.date, template: () => `${today()}\${}` },
  { label: "Template…", detail: "Ctrl+Alt+T", section: "Insert", icon: ICONS.template, run: () => handlers.insertTemplate?.() },
];

function inCodeOrTable(state, pos) {
  for (let node = syntaxTree(state).resolveInner(pos, -1); node; node = node.parent) {
    if (/^(FencedCode|CodeBlock|InlineCode|Frontmatter|Table|HTMLBlock|CommentBlock)$/.test(node.name)) return true;
  }
  return false;
}

function applyItem(item) {
  if (item.run) {
    return (view, _completion, from, to) => {
      view.dispatch({ changes: { from: from - 1, to }, userEvent: "input.complete" });
      item.run(view);
    };
  }
  return (view, completion, from, to) => {
    const template = typeof item.template === "function" ? item.template() : item.template;
    snippet(template)(view, completion, from - 1, to); // from - 1: the slash goes too
  };
}

const SECTIONS = Object.fromEntries(["Text", "Callouts", "Blocks", "Insert"].map((name, rank) => [name, { name, rank }]));

const OPTIONS = SLASH_ITEMS.map((item, index) => ({
  label: item.label,
  detail: item.detail,
  iconSvg: item.icon,
  section: SECTIONS[item.section],
  boost: -index / 100, // keep the menu's own order when nothing is typed
  apply: applyItem(item),
}));

/** Completion source: "/" (plus a filter) alone on a line, outside code and tables. */
export function slashCompletions(context) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  const match = /^\s*\/([\w' ]*)$/.exec(before);
  if (!match || line.text.slice(before.length).trim() !== "" || inCodeOrTable(context.state, context.pos)) return null;
  // Matching runs on the query after the slash; choosing an item removes the slash too.
  return { from: context.pos - match[1].length, options: OPTIONS, validFor: /^[\w' ]*$/ };
}
