// The renderer's view of the app: the latest state snapshot pushed by the
// main process, plus UI-only state (palettes, sidebar mode, focus mode…).

import type { AppState, ContextMenuParams, EditAction, EditorMessage, EditorPane, TreeNode, UiRequest, WorkspaceUi } from "@shared/ipc";
import { findLeaf, singlePane, type PaneMode } from "@core/layout";
import { defaultSettings, type Settings } from "@shared/settings";
import { titleFromContent } from "@core/autoTitle";
import { isNote } from "@core/paths";
import { activePane, call, editor, editorFor, host, run, setActivePane } from "./host";
import { buildContextMenu, FORMAT_COMMANDS, mermaidCodeAt, type ContextActions, type ContextTarget } from "./contextMenu";
import { commandById } from "./commands";
import { menu } from "./menu.svelte";

/** Quick Open used as a picker: notes only, `onPick` gets the chosen path (QO-08). */
export interface NotePick {
  /** The field's placeholder, e.g. "Merge into…". */
  title: string;
  /** Notes left out (the one being merged). */
  exclude: string[];
  onPick: (path: string) => void;
}

/** The note composer's dialogs (FOP-14, FOP-15). */
export type ComposerRequest =
  | { kind: "extract"; path: string; from: number; to: number; text: string; defaultName: string }
  | { kind: "merge"; source: string; target: string };

class AppStore {
  state = $state<AppState>({
    vault: null,
    recentVaults: [],
    settings: defaultSettings,
    errorMessage: null,
    version: "",
    isDark: true,
    update: { status: "idle", currentVersion: "", showPrompt: false },
    quickCapture: { registered: false, error: null },
    spelling: { available: [], active: [] },
    snippets: [],
  });
  tree = $state<TreeNode[]>([]);
  /** The UI has received its first state (avoid flashing the welcome view). */
  loaded = $state(false);

  // UI-only state
  quickOpen = $state<{ query: string; mode: "notes" | "commands"; pick?: NotePick } | null>(null);
  templatePicker = $state<"insert" | "newNote" | null>(null);
  /** The note composer's name prompt or merge confirmation, or null. */
  composer = $state<ComposerRequest | null>(null);
  sidebarMode = $state<"files" | "search" | "tasks">("files");
  searchFocusRequest = $state(0);
  /** Bumped to open the daily-notes calendar from a command (DAY-07). */
  calendarRequest = $state(0);
  searchText = $state("");
  focusMode = $state(false);
  settingsOpen = $state(false);
  aboutOpen = $state(false);
  /** File › Version History… for the open note (HIS-02). */
  historyOpen = $state(false);
  /** The sync conflict copy being reviewed (UI-41), or null. */
  syncReview = $state<string | null>(null);
  /** The tag Rename Tag… is renaming (FOP-13), or null. */
  renamingTag = $state<string | null>(null);
  /** The attachment Rename Attachment… is renaming (vault path), or null. */
  renamingAttachment = $state<string | null>(null);
  /** Graph view (UI-42): open, and what it showed last time. */
  graphOpen = $state(false);
  vaultHealthOpen = $state(false);
  graphScope = $state<"vault" | "local">("vault");
  graphDepth = $state(1);
  /** Cursor and selection in the editor (status bar). */
  cursor = $state({ line: 1, column: 1, selectedWords: 0, selectedCharacters: 0 });
  /** Active markdown formats at the cursor (formatting bar highlights). */
  activeFormats = $state<string[]>([]);
  /** The editor's current text for the shown note (word counts). */
  text = $state("");
  /** What the canvas viewer shows, for the status bar (UI-45); null when no canvas is open or it couldn't be read. */
  canvasStats = $state<{ cards: number; connections: number } | null>(null);
  /** What the Base view shows, for the status bar's "N notes" (UI-46); null when no base is open. */
  baseStats = $state<{ rows: number } | null>(null);
  /** The editor last focused: the primary pane's ("main"), another pane's (its id, UI-40) or a stacked tab's ("tab:<id>", UI-48). */
  pane = $state<EditorPane>("main");
  editorReady = $state(false);
  /** Focus was requested while the main editor host was hidden (e.g. EmptyEditor showing); retry once visible. */
  pendingMainFocus = $state(false);
  /** Save Layout As… / Delete… (UI-49), or null. */
  workspaceDialog = $state<"save" | "delete" | null>(null);
  /** Panel widths (UI-02): sidebar 200–400 (260), inspector 240–420 (250); remembered in localStorage. */
  sidebarWidth = $state(storedWidth("sidebarWidth", 260));
  inspectorWidth = $state(storedWidth("inspectorWidth", 250));

  get vault() {
    return this.state.vault;
  }

  get settings(): Settings {
    return this.state.settings;
  }

  get doc() {
    return this.state.vault?.doc ?? null;
  }

  /** A pane's view mode: its own (UI-47) or, for the primary pane and stacked tabs, the editor mode setting. */
  paneMode(pane: EditorPane): PaneMode {
    const own = pane !== "main" ? findLeaf(this.vault?.layout ?? singlePane(), pane)?.mode : undefined;
    if (own) return own;
    const mode = this.settings.editorMode;
    return mode === "livePreview" ? "live" : mode;
  }

  /** The side panels' state a workspace remembers (UI-49). */
  workspaceUi(): WorkspaceUi {
    const s = this.settings;
    return { showSidebar: s.showSidebar, showInspector: s.showInspector, sidebarWidth: this.sidebarWidth, inspectorWidth: this.inspectorWidth, sidebarMode: this.sidebarMode, inspectorTab: s.inspectorTab };
  }

  applyWorkspaceUi(ui: WorkspaceUi | null) {
    if (!ui) return;
    this.setSetting("showSidebar", ui.showSidebar);
    this.setSetting("showInspector", ui.showInspector);
    this.setSetting("inspectorTab", ui.inspectorTab);
    this.sidebarMode = ui.sidebarMode;
    this.sidebarWidth = Math.min(400, Math.max(200, ui.sidebarWidth));
    this.inspectorWidth = Math.min(420, Math.max(240, ui.inspectorWidth));
    rememberWidth("sidebarWidth", this.sidebarWidth);
    rememberWidth("inspectorWidth", this.inspectorWidth);
  }

  /** The focused pane is in reading view: no formatting (UI-40, UI-47). */
  get readingView() {
    return this.paneMode(this.pane) === "reading";
  }

  start() {
    // Uncaught errors in the window go to main's log (userData/logs/holocron.log),
    // at most a few per session so a loop can't flood it.
    let reported = 0;
    const report = (what: string) => {
      if (reported++ < 20) run("reportError", what);
    };
    window.addEventListener("error", (event) => {
      const detail = event.error instanceof Error ? (event.error.stack ?? event.error.message) : event.message;
      report(`${detail} (${event.filename}:${event.lineno})`);
    });
    window.addEventListener("unhandledrejection", (event) => {
      const reason: unknown = event.reason;
      report(`Unhandled rejection: ${reason instanceof Error ? (reason.stack ?? reason.message) : String(reason)}`);
    });

    host.onState((state) => {
      this.applyState(state);
      // The focused pane closed (or the vault changed): commands go back to the primary pane.
      const layout = state.vault?.layout;
      const tabs = state.vault?.tabs ?? [];
      const exists = this.pane === "main" || (layout && findLeaf(layout, this.pane) !== null) || tabs.some((tab) => state.vault?.stackTabs && "tab:" + tab.id === this.pane);
      if (!exists) this.focusPane("main");
    });
    host.onTree((tree) => (this.tree = tree));
    host.onUi((request: UiRequest) => this.handleUi(request));
    // Capture phase, so it's seen even when a component stops propagation; whether
    // that component prevented the default is read later, from the event itself.
    window.addEventListener("contextmenu", (event) => (this.lastContextMenu = { event, time: performance.now() }), true);
    // In Tauri/WebView2 there is no Electron `webContents.on("context-menu")`, so
    // handle unhandled right-clicks right here and query Rust for spelling suggestions.
    if ("__TAURI_INTERNALS__" in window) {
      window.addEventListener("contextmenu", (event) => {
        if (event.defaultPrevented) return;
        event.preventDefault();
        void this.openWebViewContextMenu(event);
      });
    }
    // Main → editor calls (setDocument, applyExternalEdits, …), REQUIREMENTS §2.1.
    host.onEditorCall(({ method, args, pane }) => {
      const api = editorFor(pane);
      const target = api?.[method];
      if (typeof target === "function") target.apply(api, args);
      if (method === "focus" && (pane ?? "main") === "main") {
        const editorEl = document.getElementById("editor");
        this.pendingMainFocus = !editorEl || !editorEl.contains(document.activeElement);
      }
      // Loading a note or applying a disk change doesn't post "change"; keep word counts current.
      if ((pane ?? "main") !== activePane()) return;
      if (method === "setDocument") this.text = String(args[0] ?? "");
      else if (method === "applyExternalEdits") this.text = String(args[1] ?? "");
    });
    window.holocronEditorPost = (message: EditorMessage) => {
      if ((message.pane ?? "main") === activePane()) this.tapEditor(message);
      if (message.type === "copy") {
        void navigator.clipboard.writeText(message.text);
        return;
      }
      if (message.type === "insertTemplate") {
        this.templatePicker = "insert";
        return;
      }
      if (message.type === "copyRich") {
        // Main only overwrites the clipboard if it still holds this copy's text.
        call("writeClipboard", message.text, message.html).catch((error: unknown) => console.error("[writeClipboard]", error));
        return;
      }
      host.postEditor(message);
    };
    void call<AppState>("getState").then((state) => {
      this.applyState(state);
    });
    void call<TreeNode[]>("getTree").then((tree) => (this.tree = tree));
  }

  /**
   * Reconciles a pushed AppState snapshot onto `this.state` in place so
   * unchanged fields (`settings`, `snippets`, `isDark`…) keep stable Svelte 5
   * signals and don't trigger redundant theme/hotkey/editor effects.
   */
  private applyState(next: AppState) {
    const cur = this.state;
    cur.vault = next.vault;
    cur.recentVaults = next.recentVaults;
    if (!sameJson(cur.settings, next.settings)) cur.settings = next.settings;
    if (cur.errorMessage !== next.errorMessage) cur.errorMessage = next.errorMessage;
    if (cur.version !== next.version) cur.version = next.version;
    if (cur.isDark !== next.isDark) cur.isDark = next.isDark;
    if (!sameJson(cur.update, next.update)) cur.update = next.update;
    if (cur.quickCapture.registered !== next.quickCapture.registered || cur.quickCapture.error !== next.quickCapture.error) {
      cur.quickCapture = next.quickCapture;
    }
    if (!sameJson(cur.spelling, next.spelling)) cur.spelling = next.spelling;
    if (!sameSnippets(cur.snippets, next.snippets)) cur.snippets = next.snippets;
    this.loaded = true;
  }

  /** An editor got focus: commands and the status bar follow it from now on; main remembers the layout's focused pane. */
  focusPane(pane: EditorPane) {
    if (pane === this.pane) return;
    setActivePane(pane);
    this.pane = pane;
    this.text = editor()?.getText() ?? "";
    // A stacked tab's column belongs to the primary pane.
    const layoutPane = pane.startsWith("tab:") ? "main" : pane;
    if (this.vault && this.vault.layout.focused !== layoutPane) run("focusPane", layoutPane);
  }

  /** Watches editor messages for the status bar. */
  private tapEditor(message: EditorMessage) {
    if (message.type === "change") this.text = message.text;
    else if (message.type === "selection") {
      this.cursor = {
        line: message.line,
        column: message.column,
        selectedWords: message.selectedWords ?? 0,
        selectedCharacters: message.selectedCharacters ?? 0,
      };
      if (message.formats) this.activeFormats = message.formats;
    } else if (message.type === "ready") this.editorReady = true;
  }

  private handleUi(request: UiRequest) {
    switch (request.type) {
      case "quickOpen":
        this.showQuickOpen(request.query);
        break;
      case "showSearch":
        this.showSearch(request.query);
        break;
      case "templatePicker":
        this.templatePicker = request.mode;
        break;
      case "contextMenu":
        this.showContextMenu(request);
        break;
      case "beep":
        break;
    }
  }

  /** The last DOM contextmenu event; main's context-menu request follows it. */
  private lastContextMenu: { event: MouseEvent; time: number } | null = null;

  /** Right-click in the editor or a text field (main's context-menu event). */
  private showContextMenu(params: ContextMenuParams) {
    const last = this.lastContextMenu && performance.now() - this.lastContextMenu.time < 2000 ? this.lastContextMenu.event : null;
    this.lastContextMenu = null;
    // A component already showed its own menu (file tree, tabs, tables…).
    if (last?.defaultPrevented) return;
    const element = last?.target instanceof Element ? last.target : null;
    const target = describeTarget(element);
    const focused = document.activeElement;
    const restoreFocus = () => {
      if (focused instanceof HTMLElement && focused.isConnected && focused !== document.body) focused.focus({ preventScroll: true });
    };
    const diagram = element?.closest(".cm-mermaid") as (HTMLElement & { expand?: (() => void) | null }) | null;
    const edit = (action: EditAction) => run("editAction", action);
    const clickedImg = element?.closest("img") as HTMLImageElement | null;
    const actions: ContextActions = {
      replaceMisspelling: (word) => run("replaceMisspelling", word),
      addToDictionary: (word) => {
        void call("addToDictionary", word).then(() => {
          // Chromium only re-checks text it's told to: toggling spellcheck clears the stale underline.
          if (!(focused instanceof HTMLElement)) return;
          const wasOn = focused.spellcheck;
          focused.spellcheck = false;
          requestAnimationFrame(() => (focused.spellcheck = wasOn));
        });
      },
      openLink: (link, newTab) => run("openLink", link, newTab),
      openLinkInSplit: (link, direction) => run("openLinkInSplit", link, direction),
      openUrl: (url) => host.postEditor({ type: "openURL", url }),
      copyText: (text) => void navigator.clipboard.writeText(text),
      searchTag: (tag) => this.showQuickOpen(`#${tag}`),
      expandDiagram: () => diagram?.expand?.(),
      copyDiagram: () => void copyDiagram(diagram),
      copyImage: () => run("copyImageAt", clickedImg?.src ?? params.x, params.y),
      openImage: (src) => run("openImage", src),
      showImageInFolder: (src) => run("showAssetInFolder", src),
      renameImage: (src) => {
        void call<string | null>("resolveAssetPath", src).then((vaultPath) => {
          if (vaultPath) this.renamingAttachment = vaultPath;
        });
      },
      copyImagePath: (src) => {
        void call<string | null>("resolveAssetPath", src).then((vaultPath) => {
          if (vaultPath) void navigator.clipboard.writeText(vaultPath);
        });
      },
      edit,
      copyMarkdown: () => editor()?.run("copyMarkdown"),
      pastePlainText: () => {
        if (!editor()?.run("pastePlainText")) edit("pasteAndMatchStyle");
      },
      selectAll: () => {
        const content = element?.closest(".cm-content");
        if (target.inEditor && !params.isEditable && content) window.getSelection()?.selectAllChildren(content);
        else edit("selectAll");
      },
    };
    const format = FORMAT_COMMANDS.flatMap(({ id, label }) => {
      const command = commandById.get(id);
      return command ? [{ label, shortcut: command.shortcut, run: command.run }] : [];
    });
    const extractCommand = commandById.get("extractSelection");
    const extract = extractCommand && (extractCommand.enabled?.() ?? true) ? { label: extractCommand.title, run: extractCommand.run } : undefined;
    const entries = buildContextMenu(params, target, actions, format, extract);
    if (!entries.length) return;
    menu.open(entries, last?.clientX ?? params.x, last?.clientY ?? params.y, { onClose: restoreFocus });
  }

  /** Builds ContextMenuParams from the DOM for Tauri/WebView2 right-clicks. */
  private async openWebViewContextMenu(event: MouseEvent) {
    const el = event.target instanceof Element ? event.target : null;
    const editableEl = el?.closest("input, textarea, [contenteditable='true'], .cm-content");
    const isEditable = Boolean(editableEl && !(editableEl instanceof HTMLInputElement && editableEl.readOnly) && !(editableEl instanceof HTMLTextAreaElement && editableEl.readOnly));
    const sel = window.getSelection();
    const selectionText = (sel?.toString() ?? "").trim();
    const img = el?.closest("img") as HTMLImageElement | null;
    const anchor = el?.closest("a[href]") as HTMLAnchorElement | null;

    let misspelledWord = "";
    let suggestions: string[] = [];
    if (isEditable && this.settings.spellCheck) {
      const candidate = selectionText || wordAtPoint(event.clientX, event.clientY);
      if (candidate && /^[a-zA-Z'\u2019-]{2,40}$/.test(candidate)) {
        try {
          const res = await call<{ misspelled: boolean; suggestions: string[] }>("spellSuggestions", candidate);
          if (res?.misspelled) {
            misspelledWord = candidate;
            suggestions = res.suggestions ?? [];
          }
        } catch {
          // Ignore spellcheck lookup failures.
        }
      }
    }

    const params: ContextMenuParams = {
      x: event.clientX,
      y: event.clientY,
      misspelledWord,
      suggestions,
      isEditable,
      selectionText,
      editFlags: {
        canCut: isEditable && selectionText.length > 0,
        canCopy: selectionText.length > 0,
        canPaste: isEditable,
        canSelectAll: true,
        canUndo: isEditable,
        canRedo: isEditable,
      },
      linkURL: anchor?.href ?? "",
      mediaType: img ? "image" : "none",
    };
    // Preserve lastContextMenu for showContextMenu's target inspection, clearing defaultPrevented check.
    this.lastContextMenu = { event: { target: event.target, clientX: event.clientX, clientY: event.clientY, defaultPrevented: false } as unknown as MouseEvent, time: performance.now() };
    this.showContextMenu(params);
  }

  showQuickOpen(query = "") {
    if (!this.vault && !query.startsWith(">")) return;
    this.quickOpen = { query, mode: query.startsWith(">") ? "commands" : "notes" };
  }

  showCommandPalette() {
    this.quickOpen = { query: ">", mode: "commands" };
  }

  /** Quick Open as a note picker (QO-08). */
  pickNote(pick: NotePick) {
    if (!this.vault) return;
    this.quickOpen = { query: "", mode: "notes", pick };
  }

  /** The note the focused editor shows: the active tab's, a stacked tab's (UI-48) or another pane's (UI-40). */
  private get editedPath(): string | null {
    const pane = this.pane;
    if (pane === "main") return this.doc?.path ?? null;
    if (pane.startsWith("tab:")) {
      const tab = this.vault?.tabs.find((candidate) => "tab:" + candidate.id === pane);
      return tab?.path && isNote(tab.path) ? tab.path : null;
    }
    const info = this.vault?.panes[pane];
    return info?.kind === "note" ? info.path : null;
  }

  /** Extract Selection to New Note… (FOP-14): asks for a name, then main does the rest. */
  extractSelection() {
    const path = this.editedPath;
    const selection = editor()?.getSelection();
    if (!path || !selection || selection.from === selection.to || this.readingView) return;
    this.composer = { kind: "extract", path, ...selection, defaultName: titleFromContent(selection.text) ?? "" };
  }

  /** Merge Note Into… (FOP-15): pick the target, then confirm. */
  mergeNote() {
    const source = this.editedPath;
    if (!source) return;
    this.pickNote({ title: "Merge into…", exclude: [source], onPick: (target) => (this.composer = { kind: "merge", source, target }) });
  }

  /** Split Note at Heading… (FOP-16): the section around the cursor. */
  splitAtHeading() {
    const path = this.editedPath;
    if (!path || this.readingView) return;
    run("splitAtHeading", path, this.cursor.line);
  }

  /** Opens the file picker and inserts the chosen attachments at the focused editor's cursor. */
  async attachFiles() {
    if (!this.vault || this.readingView) return;
    const texts = await call<string[] | undefined>("pickAttachments", this.editedPath);
    if (texts?.length) editor()?.insertAtCursor(texts.join("\n"));
  }

  showSearch(query?: string) {
    if (!this.vault) return;
    this.sidebarMode = "search";
    if (!this.settings.showSidebar) this.setSetting("showSidebar", true);
    if (query !== undefined) this.searchText = query;
    this.searchFocusRequest++;
  }

  /** The sidebar's Tasks view (TSK-02). */
  showTasks() {
    if (!this.vault) return;
    this.sidebarMode = "tasks";
    if (!this.settings.showSidebar) this.setSetting("showSidebar", true);
  }

  setSetting<K extends keyof Settings>(key: K, value: Settings[K]) {
    // Optimistic, so toggles feel instant; main pushes the sanitized result.
    this.state.settings = { ...this.state.settings, [key]: value };
    run("setSetting", key, value);
  }

  toggleReadingView() {
    const s = this.settings;
    this.setSetting("editorMode", s.editorMode === "reading" ? s.lastEditingMode : "reading");
  }

  toggleSourceMode() {
    this.setSetting("editorMode", this.settings.editorMode === "source" ? "livePreview" : "source");
  }
}

export const app = new AppStore();

function storedWidth(key: string, fallback: number) {
  try {
    const value = Number(localStorage.getItem(key));
    return Number.isFinite(value) && value > 0 ? value : fallback;
  } catch {
    return fallback;
  }
}

export function rememberWidth(key: "sidebarWidth" | "inspectorWidth", value: number) {
  try {
    localStorage.setItem(key, String(value));
  } catch {
    // Not important.
  }
}

/** What a right-click landed on, read from the DOM (see contextMenu.ts). */
function describeTarget(element: Element | null): ContextTarget {
  // The editor's text, not its find panel or a field inside it.
  if (!element || element.closest("input, textarea, select") || !element.closest("#editor .cm-content")) return { inEditor: false };
  const target: ContextTarget = { inEditor: true };
  const data = (selector: string, key: string) => (element.closest(selector) as HTMLElement | null)?.dataset[key] || undefined;
  const wikilink = data(".cm-wikilink[data-target]", "target");
  const url = data(".cm-md-link[data-href]", "href");
  const tag = data(".cm-tag[data-tag]", "tag");
  if (wikilink) target.wikilink = wikilink;
  if (url) target.url = url;
  if (tag) target.tag = tag;
  const diagram = element.closest(".cm-mermaid") as (HTMLElement & { expand?: (() => void) | null }) | null;
  // Copy Image needs the diagram's source, which only the main editor's text has (not an embed's).
  if (diagram?.expand) target.diagram = { canCopy: diagram.dataset.pos !== undefined && diagram.closest(".cm-editor")?.parentElement?.id === "editor" };
  else if (element instanceof HTMLImageElement && element.src) target.image = element.src;
  return target;
}

/** Puts a Mermaid diagram on the clipboard as a PNG (like the diagram viewer's Copy Image). */
async function copyDiagram(diagram: HTMLElement | null) {
  const draw = (window as { holocronDiagramImage?: (code: string, options: { theme: string }) => Promise<{ dataUrl: string }> }).holocronDiagramImage;
  const code = diagram && mermaidCodeAt(editor()?.getText() ?? "", Number(diagram.dataset.pos));
  if (!draw || !code) return;
  try {
    const { dataUrl } = await draw(code, { theme: document.documentElement.classList.contains("hc-light") ? "light" : "dark" });
    const bytes = Uint8Array.from(atob(dataUrl.slice(dataUrl.indexOf(",") + 1)), (c) => c.charCodeAt(0));
    await navigator.clipboard.write([new ClipboardItem({ "image/png": new Blob([bytes], { type: "image/png" }) })]);
  } catch (error) {
    console.warn("Copy image failed:", error);
  }
}

function sameJson(a: unknown, b: unknown): boolean {
  return a === b || JSON.stringify(a) === JSON.stringify(b);
}

function sameSnippets(a: AppState["snippets"], b: AppState["snippets"]): boolean {
  return a.length === b.length && a.every((item, i) => item.name === b[i]!.name && item.enabled === b[i]!.enabled && item.css === b[i]!.css);
}

function wordAtPoint(x: number, y: number): string {
  const doc = document as Document & { caretRangeFromPoint?: (x: number, y: number) => Range | null };
  const range = doc.caretRangeFromPoint?.(x, y);
  if (!range || range.startContainer.nodeType !== Node.TEXT_NODE) return "";
  const text = range.startContainer.textContent ?? "";
  let start = range.startOffset;
  let end = start;
  const isWordChar = (ch: string) => /[a-zA-Z'\u2019-]/.test(ch);
  while (start > 0 && isWordChar(text[start - 1]!)) start--;
  while (end < text.length && isWordChar(text[end]!)) end++;
  return text.slice(start, end);
}
