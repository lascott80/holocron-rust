// Tauri v2 host bridge (replaces Electron's preload/index.ts).
// Exposes the exact same `window.holocronHost` contract so the Svelte UI and
// CodeMirror editor work unchanged on top of the Rust backend.

import { invoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Channels, type AppState, type EditorCall, type EditorMessage, type EditorPane, type TreeNode, type UiRequest } from "@shared/ipc";

function listen<T>(eventName: string, callback: (value: T) => void): () => void {
  let disposed = false;
  let unlisten: (() => void) | null = null;
  void tauriListen<T>(eventName, (event) => {
    if (!disposed) callback(event.payload);
  }).then((fn) => {
    if (disposed) fn();
    else unlisten = fn;
  });
  return () => {
    disposed = true;
    unlisten?.();
  };
}

export interface HolocronHost {
  platform: string;
  /** Runs a named command in the Rust backend. */
  call: (name: string, ...args: unknown[]) => Promise<unknown>;
  onState: (callback: (state: AppState) => void) => () => void;
  onTree: (callback: (tree: TreeNode[]) => void) => () => void;
  onUi: (callback: (request: UiRequest) => void) => () => void;
  onEditorCall: (callback: (call: EditorCall) => void) => () => void;
  /** Editor → native messages (REQUIREMENTS §2.1). */
  postEditor: (message: EditorMessage) => void;
  /** The file system path of a dropped file (OS drops arrive via Tauri drag-drop events). */
  pathForFile: (file: File) => string;
  /** Resolves a vault asset URL for the active webview runtime. */
  assetUrl: (kind: string, target: string, from: string) => string;
  /** Native OS file drag-and-drop listener (WebView2 strips filesystem paths from DOM DragEvent). Coordinates are CSS logical pixels. */
  onOsFileDrop: (callback: (paths: string[], x: number, y: number) => void) => () => void;
  /** Native OS drag enter/over/leave feedback (CSS logical pixels). */
  onOsFileDrag?: (callback: (state: "over" | "leave", x: number, y: number) => void) => () => void;
}

const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const tauriHost: HolocronHost = {
  platform: "win32",
  call: (name: string, ...args: unknown[]): Promise<unknown> => invoke("holocron_command", { name, args }),
  onState: (callback) => listen<AppState>(Channels.state, callback),
  onTree: (callback) => listen<TreeNode[]>(Channels.tree, callback),
  onUi: (callback) => listen<UiRequest>(Channels.ui, callback),
  onEditorCall: (callback) => listen<EditorCall>(Channels.editorCall, callback),
  postEditor: (message: EditorMessage) => {
    void invoke("holocron_editor_message", { message }).catch((error: unknown) => console.error("[editorMessage]", error));
  },
  pathForFile: (file: File): string => {
    // WebView2 doesn't expose raw filesystem paths on DOM File objects;
    // native OS drops are handled via Tauri's onDragDropEvent.
    return (file as File & { path?: string }).path ?? "";
  },
  assetUrl: (kind: string, target: string, from: string): string => {
    // On Windows WebView2, custom URI schemes map to http://<scheme>.localhost/
    const base = isTauri ? "http://holocron-asset.localhost" : "holocron-asset:/";
    return `${base}/${kind}/${encodeURIComponent(target)}?from=${encodeURIComponent(from)}`;
  },
  onOsFileDrop: (callback) => {
    if (!isTauri) return () => {};
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (disposed) return;
        if (event.payload.type === "drop" && event.payload.paths.length > 0) {
          const dpr = window.devicePixelRatio || 1;
          callback(event.payload.paths, event.payload.position.x / dpr, event.payload.position.y / dpr);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  },
  onOsFileDrag: (callback) => {
    if (!isTauri) return () => {};
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (disposed) return;
        const dpr = window.devicePixelRatio || 1;
        if (event.payload.type === "enter" || event.payload.type === "over") {
          callback("over", event.payload.position.x / dpr, event.payload.position.y / dpr);
        } else if (event.payload.type === "leave" || event.payload.type === "drop") {
          callback("leave", 0, 0);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  },
};

declare global {
  interface Window {
    holocronHost: HolocronHost;
    /** Set by the renderer so it sees editor messages before they go to the backend. */
    holocronEditorPost?: (message: EditorMessage) => void;
    /** The editor's API (src/editor/main.js). */
    holocron?: EditorApi;
    /** Creates another editor, for a pane of the layout (UI-40) or a stacked tab (UI-48), named by its id. */
    holocronCreateEditor?: (parent: HTMLElement, pane: EditorPane) => EditorApi;
  }
}

if (typeof window !== "undefined" && !window.holocronHost) {
  window.holocronHost = tauriHost;
}

/** `window.holocron`, defined by the editor (REQUIREMENTS §2.1). */
export interface EditorApi {
  run(name: string): boolean;
  focus(): void;
  setMode(mode: "live" | "source" | "reading"): void;
  setFocusMode(on: boolean): void;
  setTypewriterMode?(on: boolean): void;
  setRevealMode(mode: "line" | "span"): void;
  /** The editor's shortcuts in CodeMirror spelling, from the effective hotkey map (HK-01). */
  setHotkeys(entries: { key: string; command: string }[]): void;
  setAppearance(vars: Record<string, string>, mode: "dark" | "light"): void;
  insertTable(rows: number, columns: number): void;
  insertCodeBlock?(language?: string): void;
  insertCallout?(type?: string, collapsible?: boolean): void;
  insertLink?(url?: string, label?: string): void;
  insertBlock?(kind: string): void;
  insertAtPoint(x: number, y: number, text: string): void;
  insertAtCursor(text: string): void;
  scrollToLine(line: number): void;
  moveSection(fromLine: number, beforeLine: number | null): boolean;
  getText(): string;
  /** The #tag at the cursor without the "#", or null (FOP-13). */
  tagAtCursor(): string | null;
  /** The main selection's offsets into getText() and its text ("" when nothing is selected). */
  getSelection(): { from: number; to: number; text: string };
  exportHtml(title: string): Promise<string>;
  /** Linked scrolling (UI-47): the fractional 1-based line at the top of the view, and the note's line count. */
  getScrollLine(): { line: number; lines: number };
  setScrollLine(line: number): void;
  onScroll(listener: () => void): () => void;
  /** Tears the editor down (a pane closed). */
  destroy(): void;
  /** The index changed: ```query blocks run again (debounced, §9.5). */
  indexChanged(): void;
  /** Reloads local vault images after an attachment changes on disk. */
  refreshImages?(): void;
  /** How ```base blocks are drawn: mounts the Base view into a widget's element, returning an unmount function. */
  setBlockHost(host: { mountBase: (element: HTMLElement, source: string) => () => void }): void;
  [method: string]: unknown;
}

export const host: HolocronHost = typeof window !== "undefined" ? window.holocronHost : tauriHost;

/** Runs a backend command. */
export function call<T = unknown>(name: string, ...args: unknown[]): Promise<T> {
  return host.call(name, ...args) as Promise<T>;
}

/** Fire-and-forget command; errors are logged. */
export function run(name: string, ...args: unknown[]): void {
  host.call(name, ...args).catch((error: unknown) => console.error(`[${name}]`, error));
}

/** The editors of the other panes (UI-40) and stacked tabs (UI-48), by id; "main" is `window.holocron`. */
const paneEditors = new Map<string, EditorApi>();

/** The editor that formatting commands, Find and the status bar follow: the one last focused (UI-40). */
export function editor(): EditorApi | null {
  return editorFor(activeEditorPane);
}

let activeEditorPane: EditorPane = "main";

export function activePane(): EditorPane {
  return activeEditorPane;
}

export function setActivePane(pane: EditorPane) {
  activeEditorPane = pane;
}

/** The editor for `pane` (the main one when unnamed), or null while it doesn't exist. */
export function editorFor(pane: EditorPane | undefined): EditorApi | null {
  return (pane && pane !== "main" ? paneEditors.get(pane) : window.holocron) ?? null;
}

/** Makes the editor for a pane in `parent` (the pane's component owns it) and registers it under its id. */
export function createPaneEditor(parent: HTMLElement, pane: EditorPane): EditorApi | null {
  const api = window.holocronCreateEditor?.(parent, pane) ?? null;
  if (api) paneEditors.set(pane, api);
  return api;
}

/** Forgets a pane's editor and tears it down (the pane closed). */
export function destroyPaneEditor(pane: EditorPane) {
  const api = paneEditors.get(pane);
  paneEditors.delete(pane);
  api?.destroy();
  if (activeEditorPane === pane) activeEditorPane = "main";
}
