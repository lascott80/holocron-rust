# Holocron (Rust / Tauri)

A fast, 100% local plain-files Markdown workspace in the style of Obsidian — built on **Rust + Tauri v2** with the **Svelte 5** UI and **CodeMirror 6** live-preview editor carried over from [holocron-win](https://github.com/lascott80/holocron-win).

A vault is an ordinary folder of `.md` files with zero cloud sync and zero lock-in. The full behavior spec lives in [REQUIREMENTS.md](REQUIREMENTS.md).

## Screenshots

### Dark Mode — Live Preview, Callouts, Bookmarks, Tags & Outline
![Holocron Dark Mode](docs/screenshots/holocron-dark.png)

### Light Mode — Local Graph, Backlinks & Outgoing Links
![Holocron Light Mode](docs/screenshots/holocron-light.png)

## Why Rust + Tauri v2?

| Metric | Electron (`holocron-win`) | Holocron Rust (`v0.2.0`) |
| --- | --- | --- |
| Windows installer (NSIS) | ~233 MB | **4.91 MB** |
| Standalone binary | ~180 MB unpacked | **9.23 MB** |
| Cold startup (setup / vault indexed) | ~1,800 ms | **~202 ms / ~218 ms** |
| Idle memory footprint | ~180–350 MB | **~45 MB** |

## Highlights (`v0.2.0`)

- **100% Local PDF & Screenshot Search:** Extracts text from vault PDFs using pure-Rust `lopdf` and indexes pasted screenshots/images offline with Windows' built-in WinRT OCR (`Windows.Media.Ocr`) — nothing ever leaves your vault folder.
- **Built for 50k+ Notes:** Incremental `redb` cache (`notes_v1` + `media_text_v1`) with single-note O(1) updates, trigram candidate pre-filtering, and BM25 relevance ranking.
- **Deep Links & File Associations:** Supports `holocron://open?vault=...&file=...`, `holocron://today`, `holocron://new-note`, and `holocron://capture`, plus `.md` / `.markdown` file associations and CLI flags (`--open`, `--new-note`, `--today`, `--capture`, `--hidden`).
- **Windows & Linux Builds:** Automated GitHub Actions releases for Windows (`x64` & `arm64` NSIS installers) and Linux (`.deb` & `.AppImage`).
- **Full Feature Parity:** Live preview CodeMirror 6 editor (tables, callouts, KaTeX math, Mermaid diagrams, Canvas & Bases), backlinks, unlinked mentions, local & global d3-force graph, split panes, stacked tabs, workspaces, 3-way external merge, version history, CSS snippets, attachment hygiene, Quick Capture (`Win+Alt+N`), native Windows spellcheck, Jump List, WebView2 PDF/HTML export, and GitHub Releases auto-updater.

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
