// Reading typography: blank lines between paragraphs get a class so
// Settings › Paragraph spacing can make them shorter or taller (theme.js),
// without touching the text. Blank lines inside code, frontmatter and math
// blocks keep their full height.
import { RangeSetBuilder } from "@codemirror/state";
import { Decoration, ViewPlugin } from "@codemirror/view";
import { syntaxTree } from "@codemirror/language";

const blank = Decoration.line({ class: "cm-blank-line" });
const KEEP = /^(FencedCode|CodeBlock|Frontmatter|HTMLBlock|CommentBlock)$/;

const mathToggleCache = new WeakMap();

/** Sorted 1-based line numbers of multi-line `$$` fences, cached per doc version. */
function mathToggleLines(doc) {
  let toggles = mathToggleCache.get(doc);
  if (toggles) return toggles;
  toggles = [];
  for (let n = 1; n <= doc.lines; n++) {
    const text = doc.line(n).text;
    if (text.includes("$$") && /^\s{0,3}\$\$/.test(text) && !/\$\$.*\$\$/.test(text)) toggles.push(n);
  }
  mathToggleCache.set(doc, toggles);
  return toggles;
}

/** Line numbers (1-based) of blank lines that separate paragraphs, among lines [first, last]. */
export function spacingLines(doc, tree, first, last) {
  const lines = [];
  const toggles = mathToggleLines(doc);
  // Count toggles strictly before `first` in O(log M) instead of scanning lines 1..first on every scroll.
  let toggleIndex = 0;
  let lo = 0;
  let hi = toggles.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (toggles[mid] < first) lo = mid + 1;
    else hi = mid;
  }
  toggleIndex = lo;
  let inMath = (toggleIndex & 1) === 1;
  for (let n = first; n <= last; n++) {
    if (toggleIndex < toggles.length && toggles[toggleIndex] === n) {
      inMath = !inMath;
      toggleIndex++;
    }
    if (inMath) continue;
    const line = doc.line(n);
    if (line.text.trim() !== "") continue;
    let kept = false;
    for (let node = tree.resolveInner(line.from, 1); node; node = node.parent) {
      if (KEEP.test(node.name)) {
        kept = true;
        break;
      }
    }
    if (!kept) lines.push(n);
  }
  return lines;
}

export const paragraphSpacing = ViewPlugin.fromClass(
  class {
    constructor(view) {
      this.decorations = this.build(view);
    }
    update(update) {
      if (update.docChanged || update.viewportChanged || syntaxTree(update.startState) !== syntaxTree(update.state)) {
        this.decorations = this.build(update.view);
      }
    }
    build(view) {
      const builder = new RangeSetBuilder();
      const { doc } = view.state;
      const tree = syntaxTree(view.state);
      for (const { from, to } of view.visibleRanges) {
        for (const n of spacingLines(doc, tree, doc.lineAt(from).number, doc.lineAt(to).number)) {
          builder.add(doc.line(n).from, doc.line(n).from, blank);
        }
      }
      return builder.finish();
    }
  },
  { decorations: (plugin) => plugin.decorations },
);
