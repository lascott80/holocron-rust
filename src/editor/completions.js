// Autocomplete for [[links]], [[Note#headings]], ![[embeds]], #tags, <html> tags, :emoji:, the / menu
// and frontmatter keys and values. Holocron sends the vault's notes, attachments, tags and properties via setVaultData.
import { autocompletion } from "@codemirror/autocomplete";
import { syntaxTree } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { EMOJI } from "./emojiData.js";
import { frontmatterRange, setPropertySuggestions } from "./properties.js";
import { slashCompletions } from "./slashMenu.js";

let vault = { notes: [], attachments: [], tags: [], properties: [] };
let knownNames = new Set();
let knownAttachments = new Set();
let attachmentOptions = [];

/** Whether `target` (e.g. "Note", "Folder/Note#Heading") resolves to a known note or attachment. */
export function isKnownNoteTarget(target) {
  if (!target || (knownNames.size === 0 && knownAttachments.size === 0)) return true;
  if (target.startsWith("#")) return true;
  const base = target.split("#")[0].trim().replace(/\.md$/i, "").toLowerCase();
  if (!base) return true;
  return knownNames.has(base) || knownAttachments.has(target.split("#")[0].trim().toLowerCase());
}

/**
 * notes: [{ path, title, aliases, headings: [{ text, level }], recent }]
 * attachments: [paths]; tags: [{ tag, count }]
 * properties: [{ key, count, type, values: [[value, count]] }] (IDX-07)
 */
export function setVaultData(data) {
  vault = {
    notes: data.notes ?? [],
    attachments: data.attachments ?? [],
    tags: data.tags ?? [],
    properties: data.properties ?? [],
  };
  setPropertySuggestions(vault.properties);
  // Note names that appear more than once need their path to be unambiguous.
  const counts = new Map();
  const names = new Set();
  for (const note of vault.notes) {
    const lowerTitle = note.title.toLowerCase();
    counts.set(lowerTitle, (counts.get(lowerTitle) ?? 0) + 1);
    names.add(lowerTitle);
    names.add(withoutExtension(note.path).toLowerCase());
    for (const alias of note.aliases ?? []) names.add(alias.toLowerCase());
  }
  for (const note of vault.notes) note.ambiguous = counts.get(note.title.toLowerCase()) > 1;
  knownNames = names;

  // Precompute attachment filename uniqueness & options in O(A) instead of O(A^2) per keystroke.
  const attachmentCounts = new Map();
  const attNames = new Set();
  for (const path of vault.attachments) {
    const lowerPath = path.toLowerCase();
    const name = lowerPath.split("/").pop();
    attNames.add(lowerPath);
    attNames.add(name);
    attachmentCounts.set(name, (attachmentCounts.get(name) ?? 0) + 1);
  }
  knownAttachments = attNames;
  attachmentOptions = vault.attachments.map((path) => {
    const name = path.split("/").pop();
    const unique = attachmentCounts.get(name.toLowerCase()) === 1;
    return { label: name, detail: folderOf(path), apply: applyLink(unique ? name : path) };
  });
}

let currentNote = "";

/** The note being edited (its vault path), which [[ doesn't offer as a link target. */
export function setCurrentNote(path) {
  currentNote = (path ?? "").toLowerCase();
}

/** Counts of what autocomplete knows about (for debugging). */
export function vaultDataSummary() {
  return { notes: vault.notes.length, attachments: vault.attachments.length, tags: vault.tags.length, properties: vault.properties.length };
}

function folderOf(path) {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? "" : path.slice(0, slash);
}

function withoutExtension(path) {
  return path.replace(/\.(md|markdown)$/i, "");
}

function inCode(state, pos) {
  for (let node = syntaxTree(state).resolveInner(pos, -1); node; node = node.parent) {
    if (/^(FencedCode|CodeBlock|InlineCode|Frontmatter)$/.test(node.name)) return true;
  }
  return false;
}

/** Inserts `text` and the closing ]] (unless already there), cursor after it. */
function applyLink(text) {
  return (view, _completion, from, to) => {
    const hasClose = view.state.sliceDoc(to, to + 2) === "]]";
    view.dispatch({
      changes: { from, to, insert: hasClose ? text : text + "]]" },
      selection: { anchor: from + text.length + 2 },
      userEvent: "input.complete",
    });
  };
}

function noteTarget(note) {
  return note.ambiguous ? withoutExtension(note.path) : note.title;
}

export function linkCompletions(context) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  const match = /(!?)\[\[([^[\]|\n]*)$/.exec(before);
  if (!match || inCode(context.state, context.pos)) return null;
  const isEmbed = match[1] === "!";
  const query = match[2];
  const from = context.pos - query.length;

  // [[Note#… → that note's headings
  const hash = query.indexOf("#");
  if (hash >= 0) {
    const name = query.slice(0, hash).trim().toLowerCase();
    const note = vault.notes.find(
      (n) => n.title.toLowerCase() === name || withoutExtension(n.path).toLowerCase() === name,
    );
    if (!note || !note.headings?.length) return null;
    const headingFrom = from + hash + 1;
    return {
      from: headingFrom,
      options: note.headings.map((heading, index) => ({
        label: heading.text,
        detail: "H" + heading.level,
        boost: -index / 1000,
        apply: (view, completion, f, t) => applyLink(heading.text)(view, completion, f, t),
      })),
      validFor: /^[^[\]|#\n]*$/,
    };
  }

  const options = [];
  for (const note of vault.notes) {
    if (note.path.toLowerCase() === currentNote) continue;
    const target = noteTarget(note);
    options.push({
      label: note.title,
      detail: folderOf(note.path),
      boost: note.recent ?? 0,
      apply: applyLink(target),
    });
    for (const alias of note.aliases ?? []) {
      options.push({
        label: alias,
        detail: `→ ${note.title}`,
        boost: (note.recent ?? 0) - 10, // the note's own name ranks first
        apply: applyLink(`${target}|${alias}`),
      });
    }
  }
  if (isEmbed) {
    for (const option of attachmentOptions) options.push(option);
  }
  // A link to a note that doesn't exist yet: clicking it later creates the note.
  const typed = query.trim();
  if (typed && !isEmbed && !knownNames.has(typed.toLowerCase())) {
    options.push({ label: typed, displayLabel: `Create “${typed}”`, detail: "New note", boost: -99, apply: applyLink(typed) });
  }
  // No validFor: the "Create" entry follows what's typed, so the list is rebuilt per keystroke.
  return { from, options };
}

function tagCompletions(context) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  const match = /(?:^|\s)#([\p{L}\p{N}_\-/]+)$/u.exec(before);
  if (!match || inCode(context.state, context.pos) || !vault.tags.length) return null;
  return {
    from: context.pos - match[1].length,
    options: vault.tags.map((tag) => ({ label: tag.tag, detail: String(tag.count), boost: Math.min(tag.count, 50) / 50 })),
    validFor: /^[\p{L}\p{N}_\-/]*$/u,
  };
}

// Frontmatter (ED-78): known property keys at the start of a line, and a
// key's known values after "key: " or in a "- item" line under it.
const MAX_PROPERTY_OPTIONS = 50;

/** The frontmatter line `pos` is on, when it's a property line (not the --- markers). */
function frontmatterLine(state, pos) {
  const range = frontmatterRange(state.doc);
  if (!range || pos < range.yamlFrom || pos > range.yamlTo) return null;
  return state.doc.lineAt(pos);
}

function propertyKeyCompletions(before, pos) {
  const match = /^([^\s:#\-[][^:]*)?$/.exec(before);
  if (!match) return null;
  const typed = match[1] ?? "";
  return {
    from: pos - typed.length,
    options: vault.properties.slice(0, MAX_PROPERTY_OPTIONS).map((property, index) => ({
      label: property.key,
      detail: property.count === 1 ? "1 note" : `${property.count} notes`,
      boost: -index / 1000,
      apply: `${property.key}: `,
    })),
    validFor: /^[^\s:#\-[][^:]*$/,
  };
}

function propertyValueCompletions(key, typed, pos) {
  const property = vault.properties.find((candidate) => candidate.key.toLowerCase() === key.toLowerCase());
  if (!property?.values.length) return null;
  return {
    from: pos - typed.length,
    options: property.values.slice(0, MAX_PROPERTY_OPTIONS).map(([value, count], index) => ({
      label: value,
      detail: count === 1 ? "1 note" : `${count} notes`,
      boost: -index / 1000,
    })),
    validFor: /^[^,\]\n]*$/,
  };
}

export function propertyCompletions(context) {
  if (!vault.properties.length) return null;
  const line = frontmatterLine(context.state, context.pos);
  if (!line) return null;
  const before = line.text.slice(0, context.pos - line.from);
  // "key: value" — the value so far; inside "[a, b" the item after the last comma.
  const scalar = /^([^\s:#\-[][^:]*):\s+(.*)$/.exec(before);
  if (scalar) {
    let typed = scalar[2];
    if (typed.startsWith("[")) typed = typed.slice(typed.lastIndexOf(",") + 1).replace(/^\[?\s*/, "");
    return propertyValueCompletions(scalar[1].trim(), typed, context.pos);
  }
  // "- item" under a list key: the nearest key line above.
  const item = /^\s*-\s+(.*)$/.exec(before);
  if (item) {
    for (let number = line.number - 1; number > 1; number--) {
      const text = context.state.doc.line(number).text;
      if (/^\s*-/.test(text) || /^\s/.test(text)) continue;
      const key = /^([^\s:#\-[][^:]*):\s*$/.exec(text);
      return key ? propertyValueCompletions(key[1].trim(), item[1], context.pos) : null;
    }
    return null;
  }
  return propertyKeyCompletions(before, context.pos);
}

// The inline HTML live preview renders (ED-02). Our override replaces the
// markdown language's own HTML completion, so offer these instead.
const HTML_TAGS = [
  ["kbd", "keyboard key"], ["mark", "highlight"], ["sup", "superscript"], ["sub", "subscript"],
  ["u", "underline"], ["b", "bold"], ["i", "italic"], ["s", "strikethrough"], ["small", "small text"],
  ["ins", "inserted"], ["del", "deleted"], ["br", "line break"], ["details", "collapsible block"], ["summary", "details title"],
];

/** Inserts `before` + `after` over the typed "<tag", cursor between them. */
function applyHTML(before, after) {
  return (view, _completion, from, to) => {
    view.dispatch({
      changes: { from, to, insert: before + after },
      selection: { anchor: from + before.length },
      userEvent: "input.complete",
    });
  };
}

export function htmlTagCompletions(context) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  const match = /<([a-z]*)$/i.exec(before);
  if (!match || (!match[1] && !context.explicit) || inCode(context.state, context.pos)) return null;
  return {
    from: context.pos - match[0].length,
    options: HTML_TAGS.map(([tag, detail]) => ({
      label: `<${tag}>`,
      detail,
      apply: tag === "br" ? applyHTML("<br>", "")
        : tag === "details" ? applyHTML("<details>\n<summary>", "</summary>\n\n</details>")
        : applyHTML(`<${tag}>`, `</${tag}>`),
    })),
    validFor: /^<[a-z]*$/i,
  };
}

// Emoji shortcodes (":ro" → :rocket:): inserts the shortcode, which keeps the
// file plain text; live preview shows the emoji.
const POPULAR_EMOJI = [
  "+1", "-1", "100", "smile", "smiley", "grin", "joy", "laughing", "wink", "blush", "heart_eyes", "thinking",
  "sweat_smile", "sob", "cry", "rage", "sunglasses", "partying_face", "pray", "clap", "wave", "muscle", "ok_hand",
  "raised_hands", "eyes", "heart", "fire", "sparkles", "star", "tada", "rocket", "zap", "boom", "bulb", "bug",
  "memo", "warning", "x", "white_check_mark", "heavy_check_mark", "question", "exclamation", "construction",
  "lock", "key", "link", "pushpin", "calendar", "books", "bookmark", "coffee", "tea", "beer", "pizza", "gift",
  "trophy", "checkered_flag", "chart_with_upwards_trend", "hourglass", "alarm_clock", "mag", "gear", "wrench",
  "hammer", "package", "art", "speech_balloon", "robot", "ghost", "skull", "see_no_evil", "rainbow", "sunny",
  "snowflake", "earth_americas", "house", "computer", "email", "phone", "arrow_right", "point_right",
  "rotating_light", "recycle", "pencil2", "clipboard", "lipstick", "rose", "dog", "cat", "unicorn",
];

const POPULAR_RANK = new Map(POPULAR_EMOJI.map((name, index) => [name, index]));
let emojiOptions = null;

function getEmojiOptions() {
  if (!emojiOptions) {
    emojiOptions = Object.entries(EMOJI).map(([name, emoji], index) => {
      const rank = POPULAR_RANK.get(name);
      return {
        label: `:${name}:`,
        emoji,
        // Popular ones first (in POPULAR_EMOJI order), then gemoji order: faces before objects and flags.
        boost: rank !== undefined ? 1 - rank / 1000 : -index / 10000,
      };
    });
  }
  return emojiOptions;
}

/** Draws the emoji or slash SVG icon before the label in the list. */
function renderOptionIcon(completion) {
  if (completion.emoji) {
    const span = document.createElement("span");
    span.className = "cm-completionEmoji";
    span.textContent = completion.emoji;
    return span;
  }
  if (completion.iconSvg) {
    const span = document.createElement("span");
    span.className = "cm-completionSlashIcon";
    span.innerHTML = completion.iconSvg;
    return span;
  }
  return null;
}

export function emojiCompletions(context) {
  const line = context.state.doc.lineAt(context.pos);
  const before = line.text.slice(0, context.pos - line.from);
  const match = /(?:^|\s):([\w+-]{2,})$/.exec(before);
  if (!match || inCode(context.state, context.pos)) return null;
  return { from: context.pos - match[1].length - 1, options: getEmojiOptions(), validFor: /^:[\w+-]*$/ };
}

const emojiOptionTheme = EditorView.baseTheme({
  ".cm-completionEmoji": { display: "inline-block", width: "1.6em", fontSize: "15px", lineHeight: "1" },
  ".cm-completionSlashIcon": {
    display: "inline-flex",
    alignItems: "center",
    justifyContent: "center",
    width: "18px",
    height: "18px",
    flex: "none",
    color: "var(--hc-muted)",
  },
  "li[aria-selected] .cm-completionSlashIcon": { color: "var(--hc-accent)" },
});

export const linkAutocomplete = [
  autocompletion({
    override: [linkCompletions, tagCompletions, propertyCompletions, htmlTagCompletions, emojiCompletions, slashCompletions],
    icons: false,
    activateOnTyping: true,
    maxRenderedOptions: 60,
    addToOptions: [{ render: renderOptionIcon, position: 20 }],
  }),
  emojiOptionTheme,
];

