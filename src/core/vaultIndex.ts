// In-memory index of every note's headings, links, tags and aliases. Powers
// backlinks, mentions, tags and quick open. It never reads files: the owner
// feeds it the vault's note paths (`setPaths`) and each note's text (`update`).

import { isAttachmentTarget } from "./attachments";
import { LinkResolver, parse, trimWhitespace, type NoteInfo, type Property, type Task } from "./noteParser";
import { naturalCompare, title as pathTitle } from "./paths";

export interface Backlink {
  /** Vault-relative path of the linking note. */
  source: string;
  title: string;
  /** The lines containing the links. */
  contexts: string[];
  /** 1-based line number of each context. */
  lines: number[];
}

export interface Mention {
  source: string;
  title: string;
  context: string;
  /** 1-based line number of the mention. */
  line: number;
}

export interface TagCount {
  tag: string;
  count: number;
}

/** How a frontmatter key's values are written across the vault (IDX-07). */
export type PropertyType = "text" | "list" | "number" | "checkbox" | "date" | "datetime";

export interface PropertyValueCount {
  value: string;
  /** Notes with this value. */
  count: number;
}

/** One frontmatter key across the vault: how many notes use it, its inferred type and its commonest values. */
export interface PropertyInfo {
  key: string;
  count: number;
  type: PropertyType;
  values: PropertyValueCount[];
}

export interface OutgoingLink {
  /** The link's path as written. */
  target: string;
  /** The note it resolves to, or null when it doesn't exist yet. */
  resolved: string | null;
}

/** A note (or a link to one that doesn't exist yet) in the graph view (UI-42). */
export interface GraphNode {
  /** The note's path, or "missing:<link>" for a note that doesn't exist yet. */
  id: string;
  title: string;
  tags: string[];
  missing: boolean;
}

export interface GraphData {
  nodes: GraphNode[];
  /** [from, to] node ids: a link from one note to another. */
  edges: [string, string][];
}

/** One note's checklist items for the Tasks view (TSK-02). */
export interface NoteTasks {
  path: string;
  title: string;
  tasks: Task[];
  /** Open and total items in the note, whatever the filter shows. */
  open: number;
  total: number;
}

/** A note's text, tags and properties, for full-text search. */
export interface SearchNote {
  path: string;
  text: string;
  tags: string[];
  properties: Property[];
}

export class VaultIndex {
  private notes = new Map<string, NoteInfo>();
  private texts = new Map<string, string>();
  private knownPaths = new Set<string>();
  private _resolver = new LinkResolver([]);
  private _revision = 0;
  private _propertiesRevision = 0;
  private _tagsRevision = 0;
  private _completionRevision = 0;
  /** Inverted backlinks: target path → source paths that link to it. */
  private backlinkSources = new Map<string, Set<string>>();
  /** Outgoing resolved targets per source, for O(links) incremental updates. */
  private outgoingTargets = new Map<string, Set<string>>();
  private backlinksDirty = false;

  /** Bumped on every change, so observers can check cheaply. */
  get revision(): number {
    return this._revision;
  }

  /** Bumped only when frontmatter properties change across the vault. */
  get propertiesRevision(): number {
    return this._propertiesRevision;
  }

  /** Bumped only when tags change across the vault. */
  get tagsRevision(): number {
    return this._tagsRevision;
  }

  /** Bumped when paths, aliases, headings, tags or properties change (autocomplete data). */
  get completionRevision(): number {
    return this._completionRevision;
  }

  get resolver(): LinkResolver {
    return this._resolver;
  }

  /** Every indexed note's info, by path. */
  get allNotes(): ReadonlyMap<string, NoteInfo> {
    return this.notes;
  }

  // MARK: - Updating

  /**
   * Sets the vault's note paths: rebuilds the resolver and drops removed
   * notes. Returns the paths not indexed yet, whose text should be read
   * and passed to `update`.
   */
  setPaths(paths: Iterable<string>, resolver?: LinkResolver): string[] {
    const all = [...paths];
    this._resolver = resolver ?? new LinkResolver(all);
    this.knownPaths = new Set(all);
    let propsChanged = false;
    let tagsChanged = false;
    for (const path of [...this.notes.keys()]) {
      if (!this.knownPaths.has(path)) {
        const old = this.notes.get(path);
        if (old?.properties.length) propsChanged = true;
        if (old?.tags.length) tagsChanged = true;
        this.notes.delete(path);
        this.texts.delete(path);
      }
    }
    this.backlinksDirty = true;
    this._revision++;
    this._completionRevision++;
    if (propsChanged) this._propertiesRevision++;
    if (tagsChanged) this._tagsRevision++;
    return all.filter((path) => !this.notes.has(path));
  }

  /** Whether `path` is one of the vault's notes as of the last `setPaths`. */
  hasPath(path: string): boolean {
    return this.knownPaths.has(path);
  }

  /** Re-parses a note from its text. Returns false when the text is unchanged. */
  update(path: string, text: string): boolean {
    if (this.texts.get(path) === text) return false;
    const prev = this.notes.get(path);
    const next = parse(text);
    this.texts.set(path, text);
    this.notes.set(path, next);
    if (!this.backlinksDirty) this.updateBacklinksFor(path, next);
    this._revision++;
    const propsChanged = !sameProperties(prev?.properties, next.properties);
    const tagsChanged = !sameStrings(prev?.tags, next.tags);
    if (propsChanged) this._propertiesRevision++;
    if (tagsChanged) this._tagsRevision++;
    if (propsChanged || tagsChanged || !sameStrings(prev?.aliases, next.aliases) || !sameHeadings(prev?.headings, next.headings)) {
      this._completionRevision++;
    }
    return true;
  }

  private ensureBacklinks() {
    if (!this.backlinksDirty) return;
    this.backlinkSources.clear();
    this.outgoingTargets.clear();
    for (const [source, info] of this.notes) this.indexBacklinksFor(source, info);
    this.backlinksDirty = false;
  }

  private indexBacklinksFor(source: string, info: NoteInfo) {
    if (info.links.length === 0) return;
    let targets: Set<string> | undefined;
    for (const link of info.links) {
      const target = this._resolver.resolve(link, source);
      if (target === null || target === source) continue;
      if (!targets) targets = new Set();
      if (targets.has(target)) continue;
      targets.add(target);
      let sources = this.backlinkSources.get(target);
      if (!sources) {
        sources = new Set();
        this.backlinkSources.set(target, sources);
      }
      sources.add(source);
    }
    if (targets) this.outgoingTargets.set(source, targets);
  }

  private updateBacklinksFor(source: string, info: NoteInfo) {
    const oldTargets = this.outgoingTargets.get(source);
    if (oldTargets) {
      for (const target of oldTargets) {
        const sources = this.backlinkSources.get(target);
        if (sources) {
          sources.delete(source);
          if (sources.size === 0) this.backlinkSources.delete(target);
        }
      }
      this.outgoingTargets.delete(source);
    }
    this.indexBacklinksFor(source, info);
  }

  /** Number of other notes linking to `path`, in O(1) via the inverted index. */
  backlinkCount(path: string): number {
    this.ensureBacklinks();
    return this.backlinkSources.get(path)?.size ?? 0;
  }

  // MARK: - Queries

  info(path: string): NoteInfo | null {
    return this.notes.get(path) ?? null;
  }

  /** A note's indexed text, or undefined if it hasn't been read yet. */
  text(path: string): string | undefined {
    return this.texts.get(path);
  }

  /** Every indexed note's text, tags and properties, for searching. */
  searchSnapshot(): SearchNote[] {
    return [...this.texts].map(([path, text]) => this.searchNote(path, text));
  }

  /** One note as the search worker holds it. */
  searchNote(path: string, text: string): SearchNote {
    const info = this.notes.get(path);
    return { path, text, tags: info?.tags ?? [], properties: info?.properties ?? [] };
  }

  /** Notes that link to `path`, by title. */
  backlinks(path: string): Backlink[] {
    this.ensureBacklinks();
    const sources = this.backlinkSources.get(path);
    if (!sources || sources.size === 0) return [];
    const result: Backlink[] = [];
    for (const source of sources) {
      const info = this.notes.get(source);
      if (!info) continue;
      const contexts: string[] = [];
      const lines: number[] = [];
      for (const link of info.links) {
        if (contexts.includes(link.context) || this._resolver.resolve(link, source) !== path) continue;
        contexts.push(link.context);
        lines.push(link.line);
      }
      if (contexts.length > 0) result.push({ source, title: VaultIndex.title(source), contexts, lines });
    }
    return result.sort((a, b) => naturalCompare(a.title, b.title));
  }

  /** Notes that mention `path`'s name (or an alias) in plain text without linking to it. */
  unlinkedMentions(path: string, limit = 50): Mention[] {
    const needles = [VaultIndex.title(path), ...(this.notes.get(path)?.aliases ?? [])]
      .filter((name) => [...name].length >= 3)
      .map(fold)
      .filter((needle) => needle !== "");
    if (needles.length === 0) return [];

    const result: Mention[] = [];
    for (const [source, text] of this.texts) {
      if (source === path) continue;
      // Fast whole-note screen before resolving links or scanning lines.
      const foldedAll = fold(text);
      if (!needles.some((needle) => foldedAll.includes(needle))) continue;

      let linkedLines: Set<number> | null = null;
      const links = this.notes.get(source)?.links;
      if (links?.length) {
        for (const link of links) {
          if (this._resolver.resolve(link, source) === path) {
            linkedLines ??= new Set();
            linkedLines.add(link.line);
          }
        }
      }
      let start = 0;
      let lineNumber = 0;
      while (start <= text.length) {
        const nl = text.indexOf("\n", start);
        const rawEnd = nl < 0 ? text.length : nl;
        const end = rawEnd > start && text.charCodeAt(rawEnd - 1) === 13 ? rawEnd - 1 : rawEnd;
        lineNumber++;
        if (!linkedLines?.has(lineNumber)) {
          const line = text.slice(start, end);
          const foldedLine = fold(line);
          if (needles.some((needle) => containsFoldedWord(needle, foldedLine))) {
            result.push({ source, title: VaultIndex.title(source), context: trimWhitespace(line), line: lineNumber });
            break;
          }
        }
        if (nl < 0) break;
        start = nl + 1;
      }
      if (result.length >= limit) break;
    }
    return result.sort((a, b) => naturalCompare(a.title, b.title));
  }

  /** Notes that `path` links to, de-duplicated, skipping attachments and same-note headings. */
  outgoingLinks(path: string): OutgoingLink[] {
    const seen = new Set<string>();
    const result: OutgoingLink[] = [];
    for (const link of this.notes.get(path)?.links ?? []) {
      const target = LinkResolver.linkPath(link.target);
      const key = target.toLowerCase();
      if (target === "" || isAttachmentTarget(target) || seen.has(key)) continue;
      seen.add(key);
      result.push({ target, resolved: this._resolver.resolve(link, path) });
    }
    return result;
  }

  /**
   * The vault as a graph (UI-42): every note, and an edge for each link
   * between two notes (once per pair and direction, no self-links). Links to
   * notes that don't exist yet become `missing` nodes named by the link.
   */
  graph(): GraphData {
    const nodes: GraphNode[] = [];
    const edges: [string, string][] = [];
    const missing = new Map<string, GraphNode>();
    const seen = new Set<string>();
    for (const [path, note] of this.notes) {
      nodes.push({ id: path, title: pathTitle(path), tags: note.tags, missing: false });
      for (const link of this.outgoingLinks(path)) {
        let target = link.resolved;
        if (target === null) {
          target = `missing:${link.target.toLowerCase()}`;
          if (!missing.has(target)) missing.set(target, { id: target, title: link.target.split("/").pop() ?? link.target, tags: [], missing: true });
        }
        const key = `${path}\n${target}`;
        if (target === path || seen.has(key)) continue;
        seen.add(key);
        edges.push([path, target]);
      }
    }
    return { nodes: [...nodes, ...missing.values()], edges };
  }

  /**
   * Every note's checklist items (TSK-02): notes in path order, tasks in
   * line order. `includeDone` keeps finished items; `tag` keeps only notes
   * carrying that tag (or a nested one). Notes without matching tasks are
   * left out.
   */
  allTasks(options: { includeDone?: boolean; tag?: string | null } = {}): NoteTasks[] {
    const wanted = options.tag ? options.tag.toLowerCase().replace(/^#+|#+$/g, "") : null;
    const result: NoteTasks[] = [];
    for (const [path, info] of this.notes) {
      if (wanted && !info.tags.some((t) => t.toLowerCase() === wanted || t.toLowerCase().startsWith(wanted + "/"))) continue;
      const tasks = options.includeDone ? info.tasks : info.tasks.filter((task) => !task.done);
      if (tasks.length === 0) continue;
      result.push({ path, title: VaultIndex.title(path), tasks, open: info.tasks.filter((task) => !task.done).length, total: info.tasks.length });
    }
    return result.sort((a, b) => naturalCompare(a.path, b.path));
  }

  /** Every tag with the number of notes using it, most used first. */
  allTags(): TagCount[] {
    const counts = new Map<string, TagCount>();
    for (const info of this.notes.values()) {
      for (const tag of info.tags) {
        const key = tag.toLowerCase();
        const entry = counts.get(key);
        if (entry) entry.count++;
        else counts.set(key, { tag, count: 1 });
      }
    }
    return [...counts.values()].sort((a, b) => b.count - a.count || naturalCompare(a.tag, b.tag));
  }

  /**
   * Every frontmatter key with its note count, inferred type and up to
   * `valueLimit` distinct values with counts (IDX-07). Keys match
   * case-insensitively (shown as first written); values match exactly. A
   * key is typed by the notes that give it a value: all lists → list, all
   * numbers → number, and so on; anything mixed, or only empty, is text.
   * Sorted by count, then name.
   */
  allProperties(valueLimit = 50): PropertyInfo[] {
    const keys = new Map<string, { key: string; count: number; types: Set<PropertyType>; values: Map<string, number> }>();
    for (const info of this.notes.values()) {
      const seen = new Set<string>();
      for (const property of info.properties) {
        const id = property.key.toLowerCase();
        if (seen.has(id)) continue;
        seen.add(id);
        let entry = keys.get(id);
        if (!entry) keys.set(id, (entry = { key: property.key, count: 0, types: new Set(), values: new Map() }));
        entry.count++;
        const type = propertyType(property);
        if (type) entry.types.add(type);
        for (const value of new Set(property.values)) entry.values.set(value, (entry.values.get(value) ?? 0) + 1);
      }
    }
    return [...keys.values()]
      .map(({ key, count, types, values }) => ({
        key,
        count,
        type: types.size === 1 ? [...types][0] : "text",
        values: [...values]
          .map(([value, n]) => ({ value, count: n }))
          .sort((a, b) => b.count - a.count || naturalCompare(a.value, b.value))
          .slice(0, valueLimit),
      }))
      .sort((a, b) => b.count - a.count || naturalCompare(a.key, b.key));
  }

  /** Notes tagged `tag` or a nested tag under it ("lore" matches "lore/crystals"). */
  notesTaggedWith(tag: string): string[] {
    const wanted = tag.toLowerCase().replace(/^#+|#+$/g, "");
    const result: string[] = [];
    for (const [path, info] of this.notes) {
      if (info.tags.some((t) => t.toLowerCase() === wanted || t.toLowerCase().startsWith(wanted + "/"))) result.push(path);
    }
    return result.sort(naturalCompare);
  }

  // MARK: - Helpers

  static title(path: string): string {
    return pathTitle(path);
  }

  /** Case- and accent-insensitive whole-word search (letter/digit boundaries). */
  static containsWord(word: string, line: string): boolean {
    const needle = fold(word);
    if (needle === "") return false;
    return containsFoldedWord(needle, fold(line));
  }
}

function containsFoldedWord(needle: string, haystack: string): boolean {
  for (let found = haystack.indexOf(needle); found >= 0; found = haystack.indexOf(needle, found + 1)) {
    if (isBoundary(codePointBefore(haystack, found)) && isBoundary(haystack.codePointAt(found + needle.length))) {
      return true;
    }
  }
  return false;
}

const NUMBER = /^-?\d+(\.\d+)?$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
const DATETIME = /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}$/;
const NON_ASCII = /[^\x00-\x7f]/;

/** The type one note's value suggests for its key, or null when it's empty and says nothing. */
function propertyType(property: { values: string[]; list?: boolean }): PropertyType | null {
  if (property.list) return "list";
  const value = property.values[0];
  if (value === undefined || value === "") return null;
  if (/^(true|false)$/i.test(value)) return "checkbox";
  if (NUMBER.test(value)) return "number";
  if (DATE.test(value)) return "date";
  if (DATETIME.test(value)) return "datetime";
  return "text";
}

/** Lowercased with accents removed: "Ébène" → "ebene". Fast-paths pure ASCII. */
function fold(text: string): string {
  if (!NON_ASCII.test(text)) return text.toLowerCase();
  return text.normalize("NFD").toLowerCase().replace(/\p{M}/gu, "");
}

function codePointBefore(text: string, index: number): number | undefined {
  if (index <= 0) return undefined;
  const low = text.charCodeAt(index - 1);
  if (low >= 0xdc00 && low <= 0xdfff && index >= 2) {
    const high = text.charCodeAt(index - 2);
    if (high >= 0xd800 && high <= 0xdbff) return text.codePointAt(index - 2);
  }
  return low;
}

function isBoundary(codePoint: number | undefined): boolean {
  if (codePoint === undefined) return true;
  if (codePoint < 128) {
    return !((codePoint >= 48 && codePoint <= 57) || (codePoint >= 65 && codePoint <= 90) || (codePoint >= 97 && codePoint <= 122));
  }
  return !/[\p{L}\p{N}]/u.test(String.fromCodePoint(codePoint));
}

function sameStrings(a: readonly string[] | undefined, b: readonly string[]): boolean {
  if (!a || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

function sameHeadings(a: readonly { level: number; text: string }[] | undefined, b: readonly { level: number; text: string }[]): boolean {
  if (!a || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i].level !== b[i].level || a[i].text !== b[i].text) return false;
  return true;
}

function sameProperties(a: readonly Property[] | undefined, b: readonly Property[]): boolean {
  if (!a || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i].key !== b[i].key || Boolean(a[i].list) !== Boolean(b[i].list) || !sameStrings(a[i].values, b[i].values)) return false;
  }
  return true;
}
