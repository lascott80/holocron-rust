# Holocron (Rust / Tauri)

A fast, 100% local plain-files Markdown workspace in the style of Obsidian — built on **Rust + Tauri v2** with the **Svelte 5** UI and **CodeMirror 6** live-preview editor carried over from [holocron-win](https://github.com/lascott80/holocron-win).

A vault is an ordinary folder of `.md` files with zero cloud sync and zero lock-in. The full behavior spec lives in [REQUIREMENTS.md](REQUIREMENTS.md).

## Screenshots

### Dark Mode — Live Preview, Callouts, Bookmarks, Tags & Outline
![Holocron Dark Mode](docs/screenshots/holocron-dark.png)

### Light Mode — Local Graph, Backlinks & Outgoing Links
![Holocron Light Mode](docs/screenshots/holocron-light.png)

## Why Rust + Tauri v2?

| Metric | Electron (`holocron-win`) | Holocron Rust (`v0.3.0`) |
| --- | --- | --- |
| Windows installer (NSIS) | ~233 MB | **~4.9 MB** |
| Standalone binary | ~180 MB unpacked | **~9.3 MB** |
| Cold startup (setup / vault indexed) | ~1,800 ms | **~202 ms / ~218 ms** |
| Idle memory footprint | ~180–350 MB | **~45 MB** |

## Highlights (`v0.3.0`)

- **In-App PDF & Image Viewer + Local OCR Tools:** Open PDFs and screenshots directly in Holocron tabs or split panes with zoom, an on-demand local **Extracted / OCR Text** drawer, one-click **Copy Text**, `type:pdf` / `type:image` search filters & page-labeled PDF snippets, and an optional **Auto-OCR on pasted screenshots** collapsed callout (`> [!note]- OCR Text`). Everything runs 100% locally using pure-Rust `lopdf` and Windows' built-in WinRT OCR (`Windows.Media.Ocr`) — nothing ever leaves your vault folder.
- **Offline Related Notes & Vault Health Audit:** Pure-Rust BM25 + shared-tag/link **Related Notes** in the right inspector (`<5 ms`, zero AI downloads) and a one-click **Vault Health** modal surfacing broken wikilinks, orphan notes, duplicate titles, and largest attachments.
- **Upgraded Tasks Dashboard & Meeting Mode:** Due-date parsing (`@due(YYYY-MM-DD)`, `due:YYYY-MM-DD`, `📅 YYYY-MM-DD`), **Today / Overdue / Upcoming** filter chips, **Group by Folder** view, and **Always-on-Top** pinning for both the main window and Quick Capture.
- **Unified Quick Switcher (`Ctrl+O`):** Fuzzy-search notes, PDFs/images, `#tags`, `##headings` (jumping straight to the heading line), and `>` commands with a live side-by-side preview pane.
- **Built for 50k+ Notes:** Incremental `redb` cache (`notes_v1` + `media_text_v1`), trigram pre-filtering & BM25 ranking, virtualized file tree, chunked search results, and on-demand lazy loading for Mermaid / KaTeX / Graph / Media views.
- **Deep Links, File Associations & Cross-Platform Builds:** `holocron://` deep links (`open`, `today`, `new-note`, `capture`), `.md` / `.markdown` file associations, and automated Windows (`x64` & `arm64` NSIS) + Linux (`.deb` & `.AppImage`) releases.

## Architecture

- `src-tauri/crates/holocron-core/` — Pure Rust core engine: natural path helpers, fast Markdown parser (frontmatter, headings, wikilinks, tags, tasks), parallel `rayon` vault scanner, in-memory index, trigram index + BM25 search, backlinks, unlinked mentions, graph data, link rewriter, 3-way merge, and split-pane layout tree.
- `src-tauri/src/` — Tauri v2 desktop backend: vault lifecycle, incremental `redb` cache, offline PDF & WinRT OCR indexer, atomic writes, `notify` watcher, vault-confined `holocron-asset` URI scheme with HTTP Range streaming, deep-link / CLI router, Windows Mica vibrancy, native spellcheck, Jump List, Quick Capture, WebView2 PDF/HTML export, and auto-updater.
- `src/renderer/` — Window chrome in Svelte 5, connected to Rust via `src/renderer/src/lib/host.ts`.
- `src/editor/` — CodeMirror 6 live-preview editor.
- `src/shared/` & `src/core/` — Shared TypeScript types, themes, hotkeys, and pure frontend helpers.
- `tests/` & `scripts/` — Vitest suites (`npm test`), Cargo tests (`cargo test`), automated release smoke test (`scripts/smoke-rust.mjs`), and startup benchmark (`scripts/bench-startup.mjs`).

## Developing

```bash
npm install
npm run tauri:dev      # hot-reloading Vite frontend + Rust backend
npm run check          # Svelte / TypeScript type check
npm test               # Vitest unit tests
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

## Building a Release

```bash
npm run tauri:build
node scripts/smoke-rust.mjs
node scripts/bench-startup.mjs 3
```

Produces a compact native binary and installer in `src-tauri/target/release/bundle/`.
