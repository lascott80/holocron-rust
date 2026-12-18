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
- [x] Pure Rust `holocron-core` crate: paths, note parser, parallel vault scan, backlinks, tags, tasks, graph data, parallel full-text search
- [x] Vault opening (non-blocking background scan + index), tabs, back/forward, live editing & atomic save, note/folder create/rename/trash, bookmarks, folder watching, Windows registry fonts
- [ ] Remaining parity items from `REQUIREMENTS.md`: incremental binary index cache (`redb`/`rusqlite`), link rewriting on move/rename, 3-way external change merge, version history, Quick Capture window + global shortcut, WebView2 PDF export & print, Windows `ISpellCheckerFactory`, Taskbar Jump List, and `tauri-plugin-updater`
