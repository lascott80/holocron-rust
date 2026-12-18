// User preferences (REQUIREMENTS §13), shared by the main process and the renderer.

import { sanitizeFontFamily } from "./snippets";
import { crystalIds, darkThemeIds, DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME, lightThemeIds, type Crystal } from "./themes";
import { sanitizeHotkeys, type HotkeyMap } from "./hotkeys";

export type Appearance = "system" | "dark" | "light";
/** A crystal, or "theme": the active colour theme's own accent. */
export type Accent = Crystal | "theme";
/** The bundled choices, or "custom": any installed font named in `editorFontFamily` (§16.11). */
export type EditorFont = "system" | "serif" | "mono" | "custom";
export type EditorMode = "livePreview" | "source" | "reading";
export type InspectorTab = "outline" | "links" | "info";
/** Order of the file tree (folders always first): by name, or newest first by modification or creation time. */
export type FileSort = "name" | "nameDesc" | "modified" | "created";
/** Order of the sidebar's tag tree (UI-14): most used first, or by name. */
export type TagSort = "count" | "name";
export type SettingsTab = "general" | "appearance" | "editor" | "hotkeys" | "templates";
export type CaptureTarget = "daily" | "inbox";
export type ParagraphSpacing = "compact" | "normal" | "relaxed";
/** The reading view's font: the editor's own ("same") or another one. */
export type ReadingFont = "same" | EditorFont;
/** How images look in dark themes: as they are, dimmed, or light images (screenshots, diagrams) inverted. */
export type DarkImages = "normal" | "dim" | "invertLight";
/** While editing, which markdown shows raw: every mark on the cursor's line, or only the element the cursor is in. */
export type RevealMarkup = "line" | "span";
/** "perNote": each note's files in their own subfolder of the attachment folder; "single": all in it. */
export type AttachmentLayout = "perNote" | "single";
/** Toolbar layout density: "full" reveals all buttons that fit, "compact" keeps the minimal strip. */
export type FormattingBarDensity = "full" | "compact";

export interface Settings {
  reopenLastVault: boolean;
  updateLinksOnMove: boolean;
  /** Offer to update `[[Note#Heading]]` links when a heading is renamed (LNK-16). */
  updateHeadingLinks: boolean;
  nameNotesFromFirstLine: boolean;
  autoMergeExternalChanges: boolean;
  appearance: Appearance;
  accent: Accent;
  /** Colour theme (themes.ts id) used when the effective appearance is dark. */
  darkTheme: string;
  /** Colour theme used when the effective appearance is light. */
  lightTheme: string;
  showFormattingBar: boolean;
  /** Formatting bar layout density: "full" expands responsively, "compact" keeps the minimal strip. */
  formattingBarDensity: FormattingBarDensity;
  editorFont: EditorFont;
  /** The installed font (a family name, or a comma-separated list) used when `editorFont` is "custom". */
  editorFontFamily: string;
  editorFontSize: number;
  editorLineWidth: number;
  /** Line height as a multiple of the text size. */
  editorLineHeight: number;
  /** How tall blank lines between paragraphs are. */
  paragraphSpacing: ParagraphSpacing;
  readingFont: ReadingFont;
  /** The installed font used when `readingFont` is "custom". */
  readingFontFamily: string;
  /** The window chrome's font; "" = Segoe UI Variable (§16.3). */
  uiFontFamily: string;
  darkImages: DarkImages;
  /** Number the lines of every code block (a block can also ask with `linenos`). */
  codeLineNumbers: boolean;
  /** The sticky trail of headings above the note while you scroll. */
  showHeadingTrail: boolean;
  revealMarkup: RevealMarkup;
  /** Pasting a lone link fetches the page's title and makes it [Title](url) (ED-76). */
  fetchLinkTitles: boolean;
  /** Cap the text column at `editorLineWidth`; off = notes fill the window. */
  readableLineLength: boolean;
  /** Linked and unlinked mentions under each note's text (UI-44). */
  backlinksInNote: boolean;
  /** Keep the cursor's line vertically centred while writing. */
  typewriterMode: boolean;
  /** Optional word count goal for the status bar (0 = off). */
  wordGoal: number;
  attachmentFolder: string;
  attachmentLayout: AttachmentLayout;
  /** Automatically run local Windows OCR when pasting screenshots and insert a collapsed OCR callout. */
  autoOcrOnPaste: boolean;
  templatesFolder: string;
  dailyNoteFolder: string;
  dailyNoteFormat: string;
  dailyNoteTemplate: string;
  openDailyNoteOnLaunch: boolean;
  /** Check GitHub for a newer Holocron at launch and every 6 hours. */
  checkForUpdates: boolean;
  /** Underline misspelled words while typing (notes and quick capture). */
  spellCheck: boolean;
  /** Dictionaries (BCP 47 tags such as "en-GB"); empty = follow the Windows display language. */
  spellCheckLanguages: string[];
  /** Quick capture: a system-wide shortcut opens a small capture window (Windows). */
  quickCaptureEnabled: boolean;
  /** An Electron accelerator in canonical form ("Super+Alt+N" = Win+Alt+N); see `normalizeShortcut`. */
  quickCaptureShortcut: string;
  /** Where captures go unless changed in the capture window. */
  quickCaptureTarget: CaptureTarget;
  /** Vault path of the inbox note. */
  quickCaptureInbox: string;
  /** Closing the window hides Holocron in the notification area instead of quitting. */
  runInBackground: boolean;
  /** Start (hidden, in the notification area) when the user signs in to Windows. */
  launchAtLogin: boolean;
  editorMode: EditorMode;
  /** The mode reading view toggles back to. */
  lastEditingMode: EditorMode;
  /** File tree order (UI-10a). */
  fileSort: FileSort;
  /** Keep snapshots of notes as they're saved, for File › Version History (HIS-01). */
  keepHistory: boolean;
  /** Custom shortcuts (HK-01): only the overrides, command id → accelerator, or null for unbound. */
  hotkeys: HotkeyMap;
  // Remembered UI state
  showInspector: boolean;
  showSidebar: boolean;
  inspectorTab: InspectorTab;
  tagsExpanded: boolean;
  /** Tag tree order (UI-14). */
  tagSort: TagSort;
  bookmarksExpanded: boolean;
  /** The sidebar's Properties section (UI-14b). */
  propertiesExpanded: boolean;
  settingsTab: SettingsTab;
}

export const defaultSettings: Settings = {
  reopenLastVault: true,
  updateLinksOnMove: true,
  updateHeadingLinks: true,
  nameNotesFromFirstLine: true,
  autoMergeExternalChanges: true,
  appearance: "system",
  accent: "kyber",
  darkTheme: DEFAULT_DARK_THEME,
  lightTheme: DEFAULT_LIGHT_THEME,
  showFormattingBar: true,
  formattingBarDensity: "full",
  editorFont: "mono",
  editorFontFamily: "",
  editorFontSize: 16,
  editorLineWidth: 720,
  editorLineHeight: 1.65,
  paragraphSpacing: "normal",
  readingFont: "same",
  readingFontFamily: "",
  uiFontFamily: "",
  darkImages: "normal",
  codeLineNumbers: false,
  showHeadingTrail: true,
  revealMarkup: "line",
  fetchLinkTitles: true,
  readableLineLength: true,
  backlinksInNote: false,
  typewriterMode: false,
  wordGoal: 0,
  attachmentFolder: "Attachments",
  attachmentLayout: "perNote",
  autoOcrOnPaste: false,
  templatesFolder: "Templates",
  dailyNoteFolder: "Daily",
  dailyNoteFormat: "YYYY-MM-DD",
  dailyNoteTemplate: "",
  openDailyNoteOnLaunch: false,
  checkForUpdates: true,
  spellCheck: true,
  spellCheckLanguages: [],
  quickCaptureEnabled: true,
  // Win+Alt+N: not a Windows 11 shortcut, and no Holocron shortcut uses the
  // Windows key, so taking it system-wide never steals a key from the app or
  // from typing (AltGr = Ctrl+Alt on many layouts, so Ctrl+Alt combos can).
  quickCaptureShortcut: "Super+Alt+N",
  quickCaptureTarget: "daily",
  quickCaptureInbox: "Inbox.md",
  runInBackground: true,
  launchAtLogin: false,
  editorMode: "livePreview",
  lastEditingMode: "livePreview",
  fileSort: "name",
  keepHistory: true,
  hotkeys: {},
  showInspector: true,
  showSidebar: true,
  inspectorTab: "outline",
  tagsExpanded: true,
  tagSort: "count",
  bookmarksExpanded: true,
  propertiesExpanded: false,
  settingsTab: "general",
};

export const FONT_SIZE_RANGE = [12, 32] as const;
export const LINE_WIDTH_RANGE = [560, 1100] as const;
export const LINE_HEIGHT_RANGE = [1.3, 2.2] as const;

/** Fills in defaults and clamps values read from disk (or anywhere untrusted). */
export function sanitizeSettings(raw: Partial<Record<keyof Settings, unknown>>): Settings {
  const result = { ...defaultSettings };
  for (const key of Object.keys(defaultSettings) as (keyof Settings)[]) {
    const value = raw[key];
    if (value !== undefined && typeof value === typeof defaultSettings[key]) {
      (result as Record<string, unknown>)[key] = value;
    }
  }
  const clamp = (n: number, [lo, hi]: readonly [number, number]) => Math.min(hi, Math.max(lo, Math.round(n)));
  result.editorFontSize = clamp(result.editorFontSize, FONT_SIZE_RANGE);
  result.editorLineWidth = clamp(result.editorLineWidth, LINE_WIDTH_RANGE);
  result.wordGoal = Number.isFinite(result.wordGoal) ? Math.min(100000, Math.max(0, Math.round(result.wordGoal))) : 0;
  result.editorLineHeight = Number.isFinite(result.editorLineHeight)
    ? Math.round(Math.min(LINE_HEIGHT_RANGE[1], Math.max(LINE_HEIGHT_RANGE[0], result.editorLineHeight)) * 20) / 20
    : defaultSettings.editorLineHeight;
  const oneOf = <T extends string>(value: T, allowed: readonly T[], fallback: T) => (allowed.includes(value) ? value : fallback);
  result.appearance = oneOf(result.appearance, ["system", "dark", "light"], "system");
  result.accent = oneOf<Accent>(result.accent, ["theme", ...crystalIds], "kyber");
  result.darkTheme = oneOf(result.darkTheme, darkThemeIds, DEFAULT_DARK_THEME);
  result.lightTheme = oneOf(result.lightTheme, lightThemeIds, DEFAULT_LIGHT_THEME);
  result.editorFont = oneOf(result.editorFont, ["system", "serif", "mono", "custom"], "mono");
  result.editorFontFamily = sanitizeFontFamily(result.editorFontFamily);
  result.readingFontFamily = sanitizeFontFamily(result.readingFontFamily);
  result.uiFontFamily = sanitizeFontFamily(result.uiFontFamily);
  result.paragraphSpacing = oneOf<ParagraphSpacing>(result.paragraphSpacing, ["compact", "normal", "relaxed"], "normal");
  result.readingFont = oneOf<ReadingFont>(result.readingFont, ["same", "system", "serif", "mono", "custom"], "same");
  result.darkImages = oneOf<DarkImages>(result.darkImages, ["normal", "dim", "invertLight"], "normal");
  result.revealMarkup = oneOf<RevealMarkup>(result.revealMarkup, ["line", "span"], "line");
  result.formattingBarDensity = oneOf<FormattingBarDensity>(result.formattingBarDensity, ["full", "compact"], "full");
  result.editorMode = oneOf(result.editorMode, ["livePreview", "source", "reading"], "livePreview");
  result.lastEditingMode = oneOf(result.lastEditingMode, ["livePreview", "source"], "livePreview");
  result.inspectorTab = oneOf(result.inspectorTab, ["outline", "links", "info"], "outline");
  result.fileSort = oneOf<FileSort>(result.fileSort, ["name", "nameDesc", "modified", "created"], "name");
  result.tagSort = oneOf<TagSort>(result.tagSort, ["count", "name"], "count");
  result.settingsTab = oneOf(result.settingsTab, ["general", "appearance", "editor", "hotkeys", "templates"], "general");
  result.hotkeys = sanitizeHotkeys(result.hotkeys);
  result.attachmentLayout = oneOf<AttachmentLayout>(result.attachmentLayout, ["perNote", "single"], "perNote");
  result.quickCaptureTarget = oneOf(result.quickCaptureTarget, ["daily", "inbox"], "daily");
  result.quickCaptureShortcut = normalizeShortcut(result.quickCaptureShortcut) ?? defaultSettings.quickCaptureShortcut;
  result.spellCheckLanguages = sanitizeLanguageTags(result.spellCheckLanguages);
  return result;
}

/** Most dictionaries that can be on at once (Chromium's spell checker gets slow with many). */
export const MAX_SPELL_CHECK_LANGUAGES = 5;

/** Keeps well-formed, distinct BCP 47 tags ("en", "en-GB", "sr-Latn-RS"), at most MAX_SPELL_CHECK_LANGUAGES. */
export function sanitizeLanguageTags(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const result: string[] = [];
  for (const tag of value) {
    if (typeof tag !== "string" || !/^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$/.test(tag)) continue;
    if (result.some((seen) => seen.toLowerCase() === tag.toLowerCase())) continue;
    result.push(tag);
    if (result.length === MAX_SPELL_CHECK_LANGUAGES) break;
  }
  return result;
}

// MARK: Global shortcuts (Electron accelerators)

const MODIFIER_NAMES: Record<string, "Ctrl" | "Alt" | "Shift" | "Super"> = {
  ctrl: "Ctrl", control: "Ctrl", cmdorctrl: "Ctrl", commandorcontrol: "Ctrl",
  alt: "Alt", option: "Alt",
  shift: "Shift",
  super: "Super", meta: "Super", win: "Super", windows: "Super", cmd: "Super", command: "Super",
};

const NAMED_KEYS = [
  "Space", "Tab", "Backspace", "Delete", "Insert", "Enter", "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown",
  "Plus", "num0", "num1", "num2", "num3", "num4", "num5", "num6", "num7", "num8", "num9", "numdec", "numadd", "numsub", "nummult", "numdiv",
];
const KEY_ALIASES: Record<string, string> = { return: "Enter", esc: "Escape", del: "Delete", ins: "Insert", arrowup: "Up", arrowdown: "Down", arrowleft: "Left", arrowright: "Right" };
const PUNCTUATION = new Set([..."`-=[]\\;',./"]);

/** "Space", "N", "F5", "/"… in Electron's spelling, or null for a key a global shortcut can't use. */
function shortcutKey(raw: string): string | null {
  const lower = raw.toLowerCase();
  if (KEY_ALIASES[lower]) return KEY_ALIASES[lower];
  if (/^[a-z0-9]$/.test(lower)) return lower.toUpperCase();
  if (/^f([1-9]|1[0-9]|2[0-4])$/.test(lower)) return lower.toUpperCase();
  if (PUNCTUATION.has(raw)) return raw;
  return NAMED_KEYS.find((name) => name.toLowerCase() === lower) ?? null;
}

/**
 * A system-wide shortcut in canonical form — modifiers in the order Super
 * (the Windows key), Ctrl, Alt, Shift, then one key ("Super+Alt+N",
 * "Ctrl+Alt+Space") — or null if it isn't
 * valid Electron accelerator syntax or is unsafe to take system-wide: it
 * needs Ctrl, Alt or the Windows key (Super), so plain typing and Shift+letter
 * are never stolen from other apps. Escape is never allowed.
 */
export function normalizeShortcut(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const parts = value.trim().split("+").map((part) => part.trim());
  if (parts.length < 2 || parts.some((part) => part === "")) return null;
  const modifiers = new Set<string>();
  let key: string | null = null;
  for (const part of parts) {
    const modifier = MODIFIER_NAMES[part.toLowerCase()];
    if (modifier) {
      if (modifiers.has(modifier)) return null;
      modifiers.add(modifier);
      continue;
    }
    if (key !== null) return null; // one key only
    key = shortcutKey(part);
    if (key === null) return null;
  }
  if (key === null || key === "Escape") return null;
  if (!modifiers.has("Ctrl") && !modifiers.has("Alt") && !modifiers.has("Super")) return null;
  return [...(["Super", "Ctrl", "Alt", "Shift"] as const).filter((m) => modifiers.has(m)), key].join("+");
}

/** How a shortcut reads in menus and Settings: the Windows key is "Win". */
export function shortcutLabel(shortcut: string): string {
  return shortcut.replace(/\bSuper\b/g, "Win");
}
