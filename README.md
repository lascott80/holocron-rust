# Holocron (Rust / Tauri)

A fast, plain-files markdown notes app in the style of Obsidian — built on **Rust + Tauri v2** (WebView2) with the **Svelte 5** UI and **CodeMirror 6** live-preview editor carried over from [holocron-win](https://github.com/lascott80/holocron-win).

A vault is an ordinary folder of `.md` files; there is no database. The full behavior spec lives in [REQUIREMENTS.md](REQUIREMENTS.md).

## Architecture

- `src-tauri/crates/holocron-core/` — Pure Rust core engine: natural path helpers, fast markdown parser (frontmatter, headings, wikilinks, tags, tasks), parallel `rayon` vault scanner, in-memory index, backlinks, graph data, and parallel full-text search.
- `src-tauri/src/` — Tauri v2 desktop backend: vault lifecycle, atomic file writes, `notify` folder watcher, vault-confined `holocron-asset` URI scheme with HTTP Range support, Windows Registry font enumeration, Mica vibrancy, system tray, single-instance lock, and IPC command dispatcher.
- `src/renderer/` — Window chrome in Svelte 5, connected to Rust via `src/renderer/src/lib/host.ts`.
- `src/editor/` — CodeMirror 6 live-preview editor (shared with the Mac app).
- `src/shared/` & `src/core/` — Shared TypeScript types, themes, hotkeys, and pure frontend helpers.
- `tests/` — Vitest suites for core/editor (`npm test`) and Cargo tests for Rust (`cargo test` in `src-tauri`).

## Developing

```bash
npm install
npm run tauri:dev      # hot-reloading Vite frontend + Rust backend
npm run check          # Svelte / TypeScript type check
npm test               # Vitest unit tests
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

## Building a release

```bash
npm run tauri:build
```

Produces a compact native Windows binary and NSIS installer in `src-tauri/target/release/bundle/nsis/`.

## Migration Status (from Electron)

- [x] Tauri v2 shell, single-instance lock, Windows Mica, frameless titlebar controls, tray background mode
- [x] `holocron-asset` protocol handler with vault confinement & HTTP Range streaming
- [x] Pure Rust `holocron-core` crate: paths, note parser, parallel vault scan, backlinks, unlinked mentions + link conversion, hierarchical tag tree + tag rename, tasks, graph data, Quick Open fuzzy ranking, daily notes + templates, wikilink rewriter, frontmatter property editing, attachments, split-pane layout tree, 3-way line merge, sync conflict detection, and Obsidian-style parallel search + replace
- [x] Binary index cache (`postcard`) skipping disk reads & parsing for unchanged notes on cold launch
- [x] Full tab management, split panes, stacked tabs, workspaces, external-change auto-reload + 3-way merge + conflict resolution, sync conflict sheets, version history (`HIS-01…HIS-04`), CSS snippets, Canvas & Base read/write + `baseRows`, Note Composer (`extractSelection`, `mergeNote`, `splitAtHeading`), auto-titling from first line, heading-rename link updates, attachments & pasted screenshots, attachment hygiene (`Clean Up Unused`, `Organise Attachments`, `Empty Unused`, `Undo` via `.holocron/attachment-log.json`), OS file drag-and-drop, page title fetching, native clipboard, persistent rotating logs (`%APPDATA%\Holocron\logs\holocron.log`), interactive toast actions
- [x] Windows native integrations: window bounds & maximized persistence, live OS light/dark theme & Mica sync, Quick Capture window (`capture.html`) + global shortcut (`Win+Alt+N`), WebView2 PDF/HTML export & print, Windows `ISpellCheckerFactory` spellcheck + suggestions + user dictionary, Win32 `ICustomDestinationList` Taskbar Jump List, `tauri-plugin-autostart`, Windows Registry fonts, CLI launch args (`--open`, `--new-note`, `--today`, `--capture`, `--hidden`)
- [x] GitHub Releases auto-updater (`checkForUpdates`, `downloadUpdate`, `installUpdate`, `skipUpdate`, `dismissUpdate`, `openReleasePage`) and dual-arch (`x64` + `arm64`) CI & draft release workflow (`.github/workflows/ci.yml`)
