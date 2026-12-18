// Properties: the YAML frontmatter at the top of a note, shown as a tidy
// list of fields (tags as pills, dates formatted, booleans as checkboxes)
// that can be edited in place (ED-24…ED-26, ED-75): click a value to change
// it, add and remove list items and properties, or open the raw YAML.
import { StateField } from "@codemirror/state";
import { focusChanged, focusTracking, isEditing, setFocused } from "./focus.js";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { assetSource, currentNote } from "./images.js";
// The parsing and rewriting rules are shared with main (the Base view edits
// properties through `setProperty`, UI-46): src/core/properties.ts.
import { parseProperties, propertyType, removePropertyChange, serializeProperty, setPropertyChange, yamlScalar } from "@core/properties";

export { parseProperties, propertyType, serializeProperty, yamlScalar };

// ---------- Locating & parsing ----------

/** The frontmatter block: lines 1…n delimited by --- (or a closing ...). */
export function frontmatterRange(doc) {
  if (doc.lines < 2 || doc.line(1).text.trimEnd() !== "---") return null;
  for (let n = 2; n <= doc.lines; n++) {
    const line = doc.line(n);
    const text = line.text.trimEnd();
    if (text === "---" || text === "...") {
      const first = doc.line(1);
      return { from: first.from, to: line.to, yamlFrom: first.to + 1, yamlTo: Math.max(first.to + 1, line.from - 1) };
    }
  }
  return null;
}

/** Top-level YAML blocks: each key with its continuation lines. */
function yamlBlocks(yaml) {
  const blocks = [];
  for (const line of yaml.split("\n")) {
    const key = /^([^\s#:][^:]*):/.exec(line);
    if (key) blocks.push({ key: key[1].trim(), text: line });
    else if (blocks.length && line.trim()) blocks[blocks.length - 1].text += "\n" + line;
  }
  return blocks;
}

/**
 * Changes that merge template properties into a document's frontmatter:
 * keys the note already has are kept as they are; new ones are added (or a
 * frontmatter block is created at the top).
 */
export function mergeFrontmatterChanges(doc, yaml) {
  const incoming = yamlBlocks(yaml);
  if (!incoming.length) return [];
  const range = frontmatterRange(doc);
  if (!range) {
    return [{ from: 0, insert: "---\n" + incoming.map((b) => b.text).join("\n") + "\n---\n" }];
  }
  const existing = new Set(yamlBlocks(doc.sliceString(range.yamlFrom, range.yamlTo)).map((b) => b.key.toLowerCase()));
  const added = incoming.filter((b) => !existing.has(b.key.toLowerCase()));
  if (!added.length) return [];
  const closing = doc.lineAt(range.to);
  return [{ from: closing.from, insert: added.map((b) => b.text).join("\n") + "\n" }];
}


// ---------- Editing (ED-75) ----------

/** Changes that set `key` to `value`: rewrites its lines, or adds it (creating the frontmatter if needed). */
export function setPropertyChanges(doc, key, value) {
  return [setPropertyChange(doc.toString(), key, value)];
}

/** Changes that delete `key` and its lines. */
export function removePropertyChanges(doc, key) {
  const change = removePropertyChange(doc.toString(), key);
  return change ? [change] : [];
}

// ---------- Rendering ----------

const DATE = /^(\d{4})-(\d{2})-(\d{2})(?:[ T](\d{2}):(\d{2}))?$/;
const NUMBER = /^-?\d+(\.\d+)?$/;
const TAG_KEYS = new Set(["tags", "tag"]);
const LIST_KEYS = /^(tags|tag|aliases|alias|cssclasses)$/i;
const PROPERTY_TYPES = [["text", "Text"], ["list", "List"], ["number", "Number"], ["checkbox", "Checkbox"], ["date", "Date"], ["datetime", "Date & time"]];

// Small type glyphs (16 px grid, like diagramViewer's), one per property type.
const icon = (paths) =>
  `<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths}</svg>`;
const TYPE_ICONS = {
  text: icon('<path d="M3 4h10M8 4v9M5.5 13h5"/>'),
  list: icon('<path d="M6 4h7M6 8h7M6 12h7"/><circle cx="3" cy="4" r=".6" fill="currentColor"/><circle cx="3" cy="8" r=".6" fill="currentColor"/><circle cx="3" cy="12" r=".6" fill="currentColor"/>'),
  number: icon('<path d="M6 2.5 4.5 13.5M11.5 2.5 10 13.5M3 6h10.5M2.5 10H13"/>'),
  checkbox: icon('<rect x="2.5" y="2.5" width="11" height="11" rx="2"/><path d="M5.5 8.2 7.3 10 10.5 6.3"/>'),
  date: icon('<rect x="2.5" y="3.5" width="11" height="10" rx="1.5"/><path d="M2.5 7h11M5.5 2v3M10.5 2v3"/>'),
  datetime: icon('<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2 1.3"/>'),
};
const TYPE_NAMES = { text: "Text", list: "List", number: "Number", checkbox: "Checkbox", date: "Date", datetime: "Date & time" };

/** Known keys and values across the vault (IDX-07), offered while editing. */
let suggestions = { keys: [], values: new Map() };

/** `properties`: [{ key, count, type, values: [[value, count]] }], as the index sends them. */
export function setPropertySuggestions(properties) {
  const values = new Map();
  for (const property of properties ?? []) values.set(property.key.toLowerCase(), (property.values ?? []).map((entry) => entry[0]));
  suggestions = { keys: (properties ?? []).map((property) => property.key), values };
}

let datalistSerial = 0;

/** Attaches a <datalist> of `options` to `input`, when there are any. */
function suggest(input, options) {
  if (!options?.length) return;
  const list = element("datalist");
  list.id = `cm-property-options-${++datalistSerial}`;
  for (const option of options.slice(0, 50)) list.appendChild(Object.assign(element("option"), { value: option }));
  input.setAttribute("list", list.id);
  input.insertAdjacentElement("afterend", list);
}

function element(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function button(className, text, title) {
  const node = element("button", className, text);
  node.type = "button";
  if (title) {
    node.title = title;
    node.setAttribute("aria-label", title);
  }
  return node;
}

function renderScalar(text) {
  const wikilink = /^\[\[([^\]|]+)(?:\|([^\]]+))?\]\]$/.exec(text);
  if (wikilink) {
    const link = element("span", "cm-wikilink", wikilink[2] ?? wikilink[1]);
    link.dataset.target = wikilink[1].trim();
    return link;
  }
  if (/^https?:\/\//i.test(text)) {
    const link = element("span", "cm-md-link", text);
    link.dataset.href = text;
    return link;
  }
  const date = DATE.exec(text);
  if (date) {
    const [, y, m, d, hh, mm] = date;
    const when = new Date(Number(y), Number(m) - 1, Number(d), Number(hh ?? 0), Number(mm ?? 0));
    if (!Number.isNaN(when.getTime())) {
      const options = { year: "numeric", month: "short", day: "numeric" };
      if (hh) Object.assign(options, { hour: "numeric", minute: "2-digit" });
      const node = element("span", "cm-property-date", when.toLocaleDateString(undefined, options));
      node.title = text;
      return node;
    }
  }
  return element("span", "cm-property-text", text);
}

// After an edit the panel is redrawn; this names the field to put the cursor back in.
let pendingFocus = null;
/** Views whose inline properties header is currently collapsed. */
const collapsedViews = new WeakSet();
const PROP_CHEVRON = '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="6 9 12 15 18 9"/></svg>';

function apply(view, changes) {
  if (!changes.length) return;
  view.dispatch({ changes, userEvent: "input.properties" });
}

function todayISO(withTime = false) {
  const today = new Date();
  const pad = (n) => String(n).padStart(2, "0");
  const date = `${today.getFullYear()}-${pad(today.getMonth() + 1)}-${pad(today.getDate())}`;
  return withTime ? `${date}T${pad(today.getHours())}:${pad(today.getMinutes())}` : date;
}

class PropertiesWidget extends WidgetType {
  constructor(properties, canEdit) {
    super();
    this.properties = properties;
    this.canEdit = canEdit;
    this.key = JSON.stringify([properties, canEdit]);
  }
  eq(other) {
    return other.key === this.key;
  }
  toDOM(view) {
    const root = element("div", "cm-properties");

    // Optional frontmatter cover banner (`banner:` / `cover:`) and page icon (`icon:`).
    const bannerProp = this.properties.find((p) => /^(?:banner|cover)$/i.test(p.key) && typeof p.value === "string" && p.value.trim());
    const iconProp = this.properties.find((p) => /^icon$/i.test(p.key) && typeof p.value === "string" && p.value.trim());
    if (bannerProp || iconProp) {
      const hero = element("div", "cm-note-hero");
      if (bannerProp) {
        let raw = bannerProp.value.trim();
        const wiki = /^!?\[\[([^\]|]+)/.exec(raw);
        const md = /^!?\[[^\]]*\]\(([^)]+)\)/.exec(raw);
        if (wiki) raw = wiki[1].trim();
        else if (md) raw = md[1].trim();
        const isRemote = /^https?:\/\//i.test(raw);
        const src = isRemote ? raw : assetSource(wiki ? "embed" : "relative", raw, view.state.facet(currentNote));
        if (src) {
          const wrap = element("div", "cm-note-banner");
          const img = document.createElement("img");
          img.src = src;
          img.alt = "";
          img.draggable = false;
          img.addEventListener("error", () => wrap.remove());
          wrap.appendChild(img);
          hero.appendChild(wrap);
        }
      }
      if (iconProp) {
        const badge = element("div", "cm-note-icon" + (bannerProp ? " has-banner" : ""), iconProp.value.trim());
        hero.appendChild(badge);
      }
      root.appendChild(hero);
    }

    const isCollapsed = collapsedViews.has(view);
    if (isCollapsed) root.classList.add("is-collapsed");

    const header = element("button", "cm-properties-header");
    header.type = "button";
    header.setAttribute("aria-expanded", String(!isCollapsed));
    const chevron = element("span", "cm-properties-chevron");
    chevron.innerHTML = PROP_CHEVRON;
    const title = element("span", "cm-properties-title", "Properties");
    const count = element("span", "cm-properties-count", String(this.properties.length));
    header.append(chevron, title, count);
    header.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const next = !root.classList.contains("is-collapsed");
      if (next) collapsedViews.add(view);
      else collapsedViews.delete(view);
      root.classList.toggle("is-collapsed", next);
      header.setAttribute("aria-expanded", String(!next));
    });
    root.appendChild(header);

    const body = element("div", "cm-properties-body");
    const set = (key, value) => apply(view, setPropertyChanges(view.state.doc, key, value));
    if (!this.properties.length && !this.canEdit) body.appendChild(element("div", "cm-property-empty", "No properties"));
    for (const property of this.properties) body.appendChild(this.row(view, property, set));
    if (this.canEdit) body.appendChild(this.footer(view, set));
    root.appendChild(body);

    if (pendingFocus) {
      collapsedViews.delete(view);
      root.classList.remove("is-collapsed");
      header.setAttribute("aria-expanded", "true");
      const wanted = pendingFocus;
      requestAnimationFrame(() => {
        const target = [...root.querySelectorAll("[data-focus-key]")].find(
          (node) => node.dataset.focusKey === wanted.key && node.dataset.focusPart === wanted.part,
        );
        if (!target) return;
        pendingFocus = null;
        if (wanted.part === "edit") target.dispatchEvent(new CustomEvent("hc-edit"));
        else target.focus();
      });
    }
    return root;
  }

  row(view, { key, value, nested }, set) {
    const row = element("div", "cm-property");
    const type = propertyType({ key, value, nested });
    const glyph = row.appendChild(element("span", "cm-property-icon"));
    glyph.innerHTML = TYPE_ICONS[type];
    glyph.title = TYPE_NAMES[type];
    row.appendChild(element("span", "cm-property-key", key)).title = key;
    const cell = row.appendChild(element("span", "cm-property-value"));
    const isTags = TAG_KEYS.has(key.toLowerCase());
    if (nested) {
      cell.appendChild(element("span", "cm-property-text cm-property-nested", String(value)));
      cell.title = "Nested YAML: use Edit YAML to change it";
    } else if (typeof value === "boolean") {
      const box = cell.appendChild(element("span", "cm-task-checkbox cm-property-checkbox" + (value ? " is-checked" : "")));
      box.setAttribute("role", "checkbox");
      box.setAttribute("aria-checked", String(value));
      box.setAttribute("aria-label", key);
      box.addEventListener("mousedown", (event) => {
        event.preventDefault();
        set(key, !value);
      });
    } else if (Array.isArray(value) || isTags) {
      this.list(cell, key, Array.isArray(value) ? value : String(value ?? "").split(/[,\s]+/).filter(Boolean), isTags, set);
    } else {
      this.scalar(view, cell, key, value === null ? "" : String(value), set);
    }
    if (this.canEdit) {
      const remove = row.appendChild(button("cm-property-remove", "×", `Remove the “${key}” property`));
      remove.addEventListener("mousedown", (event) => {
        event.preventDefault();
        apply(view, removePropertyChanges(view.state.doc, key));
      });
    }
    return row;
  }

  /** Tags and other lists: pills (× removes one) and a field at the end that adds. */
  list(cell, key, items, isTags, set) {
    items.forEach((item, index) => {
      const pill = cell.appendChild(element("span", isTags ? "cm-tag" : "cm-property-pill"));
      if (isTags) {
        const tag = item.replace(/^#/, "");
        pill.textContent = `#${tag}`;
        pill.dataset.tag = tag;
      } else {
        pill.appendChild(renderScalar(item));
      }
      if (!this.canEdit) return;
      const remove = pill.appendChild(button("cm-property-pill-remove", "×", `Remove “${item}”`));
      remove.addEventListener("mousedown", (event) => {
        event.preventDefault();
        event.stopPropagation();
        pendingFocus = { key, part: "add" };
        set(key, items.filter((_, i) => i !== index));
      });
    });
    if (!this.canEdit) {
      if (!items.length) cell.appendChild(element("span", "cm-property-empty", "Empty"));
      return;
    }
    const add = cell.appendChild(element("input", "cm-property-input cm-property-add"));
    add.placeholder = items.length ? "" : "Add…";
    add.setAttribute("aria-label", `Add to ${key}`);
    add.dataset.focusKey = key;
    add.dataset.focusPart = "add";
    suggest(add, (suggestions.values.get(key.toLowerCase()) ?? []).filter((option) => !items.includes(option)));
    const commit = () => {
      const added = add.value
        .split(",")
        .map((part) => (isTags ? part.trim().replace(/^#/, "") : part.trim()))
        .filter(Boolean);
      add.value = "";
      if (!added.length) return;
      pendingFocus = { key, part: "add" };
      set(key, [...items, ...added]);
    };
    add.addEventListener("keydown", (event) => {
      if ((event.key === "Enter" || event.key === "," || event.key === "Tab") && add.value.trim()) {
        event.preventDefault();
        commit();
      } else if (event.key === "Backspace" && add.value === "" && items.length) {
        event.preventDefault();
        pendingFocus = { key, part: "add" };
        set(key, items.slice(0, -1));
      } else if (event.key === "Escape") {
        add.value = "";
        add.blur();
      }
    });
    add.addEventListener("blur", () => {
      if (add.value.trim()) commit();
    });
  }

  /** A text or date value: shown rendered (links still open), edited in a field when clicked. */
  scalar(view, cell, key, text, set) {
    const shown = text === "" ? element("span", "cm-property-empty", "Empty") : renderScalar(text);
    cell.appendChild(shown);
    if (!this.canEdit) return;
    cell.classList.add("is-editable");
    cell.dataset.focusKey = key;
    cell.dataset.focusPart = "edit";
    const isDate = DATE.test(text);
    const withTime = isDate && /[ T]\d{2}:\d{2}$/.test(text);
    // An existing "YYYY-MM-DD HH:MM" keeps its space; new values are written with a T.
    const separator = withTime && text.includes(" ") ? " " : "T";
    const isNumber = NUMBER.test(text);
    const startEditing = () => {
      if (cell.querySelector("input")) return;
      const input = element("input", "cm-property-input");
      if (isDate) {
        input.type = withTime ? "datetime-local" : "date";
        input.value = withTime ? text.replace(" ", "T") : text;
      } else if (isNumber) {
        input.type = "number";
        input.step = "any";
        input.value = text;
      } else {
        input.value = text;
        suggest(input, suggestions.values.get(key.toLowerCase()));
      }
      input.setAttribute("aria-label", key);
      cell.replaceChildren(input);
      input.focus();
      if (!isDate) input.select();
      let done = false;
      const finish = (save) => {
        if (done) return;
        done = true;
        const next = withTime ? input.value.replace("T", separator) : input.value;
        if (save && next !== text) set(key, next);
        else cell.replaceChildren(shown);
      };
      input.addEventListener("keydown", (event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          finish(true);
        } else if (event.key === "Escape") {
          event.preventDefault();
          finish(false);
          view.focus();
        }
      });
      input.addEventListener("blur", () => finish(true));
    };
    cell.addEventListener("hc-edit", startEditing);
    cell.addEventListener("mousedown", (event) => {
      // Links and tags open (livePreview.js handles those); anywhere else edits.
      if (event.target instanceof Element && event.target.closest(".cm-wikilink, .cm-md-link, .cm-tag, input")) return;
      event.preventDefault();
      startEditing();
    });
  }

  footer(view, set) {
    const footer = element("div", "cm-property-footer");
    const addButton = footer.appendChild(button("cm-property-action", "+ Add property"));
    const yamlButton = footer.appendChild(button("cm-property-action cm-property-yaml", "Edit YAML", "Show the properties as YAML"));
    yamlButton.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const range = frontmatterRange(view.state.doc);
      view.focus();
      if (range) view.dispatch({ selection: { anchor: Math.min(range.yamlFrom, range.to) }, effects: setFocused.of(true), scrollIntoView: true });
    });
    addButton.addEventListener("mousedown", (event) => {
      event.preventDefault();
      const form = element("span", "cm-property-new");
      const name = form.appendChild(element("input", "cm-property-input cm-property-name"));
      name.placeholder = "Name";
      name.setAttribute("aria-label", "Property name");
      suggest(name, suggestions.keys.filter((known) => !this.properties.some((property) => property.key === known)));
      const type = form.appendChild(element("select", "cm-property-type"));
      type.setAttribute("aria-label", "Property type");
      for (const [value, label] of PROPERTY_TYPES) type.appendChild(Object.assign(element("option", "", label), { value }));
      name.addEventListener("input", () => {
        if (LIST_KEYS.test(name.value.trim())) type.value = "list";
      });
      const cancel = () => {
        footer.replaceChildren(addButton, yamlButton);
        view.focus();
      };
      const create = () => {
        const key = name.value.trim().replace(/:+$/, "");
        if (!key) return cancel();
        const existing = this.properties.find((property) => property.key === key);
        if (existing) {
          pendingFocus = { key, part: Array.isArray(existing.value) ? "add" : "edit" };
          view.dispatch({ effects: [] });
          return;
        }
        const initial = { text: "", list: [], number: "0", checkbox: false, date: todayISO(), datetime: todayISO(true) }[type.value];
        pendingFocus = { key, part: type.value === "list" ? "add" : "edit" };
        set(key, initial);
      };
      for (const control of [name, type]) {
        control.addEventListener("keydown", (keyEvent) => {
          if (keyEvent.key === "Enter") {
            keyEvent.preventDefault();
            create();
          } else if (keyEvent.key === "Escape") {
            keyEvent.preventDefault();
            cancel();
          }
        });
      }
      footer.replaceChildren(form, yamlButton);
      name.focus();
    });
    return footer;
  }

  // The panel handles its own clicks and keys: the editor mustn't move its cursor into the YAML.
  // Clicks on tags and links still reach livePreview.js, which opens them.
  ignoreEvent(event) {
    const target = event.target instanceof Element ? event.target : null;
    return !(event.type === "mousedown" && target?.closest(".cm-tag, .cm-wikilink, .cm-md-link") && !target.closest("button"));
  }
}

// ---------- State ----------

function buildDecorations(state) {
  const range = frontmatterRange(state.doc);
  if (!range) return Decoration.none;
  if (isEditing(state, range.from, range.to)) return Decoration.none;
  const yaml = state.doc.sliceString(range.yamlFrom, range.yamlTo);
  const widget = new PropertiesWidget(parseProperties(yaml), !state.readOnly);
  return Decoration.set([Decoration.replace({ widget, block: true }).range(range.from, range.to)]);
}

const decorations = StateField.define({
  create: buildDecorations,
  update(value, transaction) {
    return transaction.docChanged || transaction.selection || focusChanged(transaction) ? buildDecorations(transaction.state) : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

export const properties = [focusTracking, decorations];
