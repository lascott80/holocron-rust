<!-- Quick Open and the command palette (§9.1, UI-24): notes by title, alias,
     folder or #tag, "Create note", and commands (">" lists commands only). -->
<script lang="ts">
  import { untrack, tick } from "svelte";
  import { Check, ChevronsRight, FileText, Hash, Image, PanelRight, Plus, Search } from "@lucide/svelte";
  import type { HeadingHit, QuickOpenMediaHit } from "@shared/ipc";
  import { fuzzyMatch, type QuickOpenHit } from "@core/quickOpen";
  import { dirname, stem } from "@core/paths";
  import { app } from "../../lib/app.svelte";
  import { commandById, commands, workspaceCommands, type Command } from "../../lib/commands";
  import { call, host, run } from "../../lib/host";
  import Modal from "./Modal.svelte";
  import Highlighted from "./Highlighted.svelte";
  import CanvasMarkdown from "../detail/CanvasMarkdown.svelte";

  const PREVIEW_KEY = "holocron:quickOpenPreview";
  let showPreview = $state(
    (() => {
      try {
        const stored = localStorage.getItem(PREVIEW_KEY);
        return stored === null ? true : stored === "1";
      } catch {
        return true;
      }
    })(),
  );
  function togglePreview() {
    showPreview = !showPreview;
    try {
      localStorage.setItem(PREVIEW_KEY, showPreview ? "1" : "0");
    } catch {}
  }

  let previewPath = $state<string | null>(null);
  let previewData = $state<{ title: string; text: string } | null>(null);
  let previewMediaText = $state<string | null>(null);
  let previewSeq = 0;

  type Row =
    | { kind: "note"; key: string; hit: QuickOpenHit }
    | { kind: "heading"; key: string; hit: HeadingHit }
    | { kind: "media"; key: string; hit: QuickOpenMediaHit }
    | { kind: "create"; key: string; name: string }
    | { kind: "command"; key: string; command: Command; indices: number[] };

  let query = $state(app.quickOpen?.query ?? "");
  let selected = $state(0);
  let hits = $state<QuickOpenHit[]>([]);
  let headingHits = $state<HeadingHit[]>([]);
  let mediaHits = $state<QuickOpenMediaHit[]>([]);
  /** The query `hits` were fetched for. */
  let hitsQuery = $state<string | null>(null);
  let list = $state<HTMLDivElement>();
  let input = $state<HTMLInputElement>();

  // Reopening while open (e.g. a tag clicked in the inspector) replaces the query.
  $effect(() => {
    const request = app.quickOpen;
    if (!request) return;
    untrack(() => {
      if (request.query !== query) {
        query = request.query;
        selected = 0;
      }
      input?.focus();
    });
  });

  const trimmed = $derived(query.replace(/^[\t\p{Zs}]+|[\t\p{Zs}]+$/gu, ""));
  /** Picking a note for another command (QO-08): notes only, no creating or commands. */
  const pick = $derived(app.quickOpen?.pick ?? null);
  const commandMode = $derived(!pick && trimmed.startsWith(">"));
  const headingMode = $derived(!pick && trimmed.startsWith("##"));
  const tagMode = $derived(!headingMode && trimmed.startsWith("#"));

  let request = 0;
  $effect(() => {
    if (commandMode || !app.vault) return;
    const text = trimmed;
    const isHeading = headingMode;
    const isPick = Boolean(pick);
    void app.vault.indexRevision;
    void app.vault.recentNotes;
    const id = ++request;
    if (isHeading) {
      const hq = text.slice(2).trim();
      call<HeadingHit[] | undefined>("quickOpenHeadings", hq, 40)
        .then((result) => {
          if (id !== request) return;
          headingHits = result ?? [];
          hits = [];
          mediaHits = [];
          hitsQuery = text;
        })
        .catch((error: unknown) => console.error("[quickOpenHeadings]", error));
      return;
    }
    const noteReq = call<QuickOpenHit[] | undefined>("quickOpen", text, 30);
    const mediaReq = !isPick && !tagMode && text !== "" ? call<QuickOpenMediaHit[] | undefined>("quickOpenMedia", text, 8) : Promise.resolve([]);
    Promise.all([noteReq, mediaReq])
      .then(([noteRes, mediaRes]) => {
        if (id !== request) return;
        hits = noteRes ?? [];
        mediaHits = mediaRes ?? [];
        headingHits = [];
        hitsQuery = text;
      })
      .catch((error: unknown) => console.error("[quickOpen]", error));
  });

  // The palette order (§11.7): the built-in list first, then every other command.
  const preferred = [
    "newNote", "today", "insertTemplate", "showNoteInExplorer", "previousDaily", "nextDaily", "newNoteFromTemplate", "newTab",
    "toggleInspector", "searchVault", "find", "openVault", "showVaultInExplorer", "closeVault",
    "appearance:system", "appearance:dark", "appearance:light", "accent:kyber", "accent:sith", "accent:jedi", "accent:gold",
  ];
  const ordered: Command[] = [
    ...preferred.map((id) => commandById.get(id)).filter((command): command is Command => Boolean(command)),
    ...commands.filter((command) => !preferred.includes(command.id)),
    ...workspaceCommands(),
  ].filter((command) => !command.hidden && command.id !== "quickOpen");

  function matchingCommands(text: string, limit: number): Row[] {
    const available = ordered.filter((command) => command.enabled?.() ?? true);
    if (text === "") return available.slice(0, limit).map((command) => ({ kind: "command", key: "command:" + command.id, command, indices: [] }));
    return available
      .map((command) => ({ command, match: fuzzyMatch(text, command.title) }))
      .filter((item) => item.match !== null)
      .sort((a, b) => b.match!.score - a.match!.score)
      .slice(0, limit)
      .map(({ command, match }) => ({ kind: "command", key: "command:" + command.id, command, indices: match!.indices }));
  }

  const loaded = $derived(commandMode || hitsQuery === trimmed);

  const sections = $derived.by((): { notes: Row[]; headings: Row[]; media: Row[]; commands: Row[] } => {
    if (commandMode) return { notes: [], headings: [], media: [], commands: matchingCommands(trimmed.slice(1).trim(), 200) };
    if (headingMode) {
      const headings: Row[] = headingHits.map((hit) => ({ kind: "heading", key: `heading:${hit.path}:${hit.line}`, hit }));
      return { notes: [], headings, media: [], commands: [] };
    }
    const notes: Row[] = hits.filter((hit) => !pick?.exclude.includes(hit.path)).map((hit) => ({ kind: "note", key: "note:" + hit.path, hit }));
    if (pick) return { notes, headings: [], media: [], commands: [] };
    const media: Row[] = mediaHits.map((hit) => ({ kind: "media", key: "media:" + hit.path, hit }));
    const plain = trimmed !== "" && !tagMode;
    if (plain) {
      const lower = trimmed.toLowerCase();
      const exact = hits.some((hit) => stem(hit.path).toLowerCase() === lower);
      if (!exact) notes.push({ kind: "create", key: "create", name: trimmed });
    }
    return { notes, headings: [], media, commands: plain ? matchingCommands(trimmed, 4) : [] };
  });
  const rows = $derived([...sections.notes, ...sections.headings, ...sections.media, ...sections.commands]);

  $effect(() => {
    if (selected >= rows.length) selected = Math.max(0, rows.length - 1);
  });

  function close() {
    app.quickOpen = null;
  }

  function onInput() {
    selected = 0;
    if (list) list.scrollTop = 0;
  }

  function move(step: number) {
    if (rows.length === 0) return;
    selected = Math.max(0, Math.min(rows.length - 1, selected + step));
    void tick().then(() => {
      const row = list?.querySelector<HTMLElement>(`[data-row="${selected}"]`);
      if (!row || !list) return;
      const box = list.getBoundingClientRect();
      const rect = row.getBoundingClientRect();
      // Show the section label above the first row too.
      if (rect.top < box.top + 6) list.scrollTop -= box.top + 6 - rect.top + (selected === 0 ? 40 : 0);
      else if (rect.bottom > box.bottom - 6) list.scrollTop += rect.bottom - box.bottom + 6;
    });
  }

  function createNote(newTab = false) {
    const name = trimmed;
    if (pick || !name || name.startsWith("#") || name.startsWith(">")) return;
    close();
    run("createNoteNamed", name, newTab);
  }

  async function activate(row: Row | undefined, newTab = false) {
    if (!row) return;
    close();
    if (row.kind === "note" && pick) pick.onPick(row.hit.path);
    else if (row.kind === "note") run("open", row.hit.path, newTab);
    else if (row.kind === "heading") run("reveal", row.hit.path, row.hit.line, 0, 0);
    else if (row.kind === "media") run("open", row.hit.path, newTab);
    else if (row.kind === "create") run("createNoteNamed", row.name, newTab);
    else {
      // Let the palette close (and focus return) before the command runs.
      await tick();
      if (row.command.enabled?.() ?? true) row.command.run();
    }
  }

  const selectedRow = $derived(rows[selected] ?? null);
  const selectedNotePath = $derived(
    selectedRow?.kind === "note"
      ? selectedRow.hit.path
      : selectedRow?.kind === "heading"
        ? selectedRow.hit.path
        : null,
  );
  const selectedMedia = $derived(selectedRow?.kind === "media" ? selectedRow.hit : null);

  $effect(() => {
    if (!showPreview) {
      previewPath = null;
      previewData = null;
      previewMediaText = null;
      return;
    }
    if (selectedMedia) {
      previewPath = selectedMedia.path;
      previewData = null;
      previewMediaText = null;
      const target = selectedMedia.path;
      const seq = ++previewSeq;
      const timer = setTimeout(() => {
        void call<string | null>("getAttachmentText", target)
          .then((txt) => {
            if (seq === previewSeq) previewMediaText = txt ?? "";
          })
          .catch(() => {
            if (seq === previewSeq) previewMediaText = "";
          });
      }, 60);
      return () => clearTimeout(timer);
    }
    if (!selectedNotePath) {
      previewPath = null;
      previewData = null;
      previewMediaText = null;
      return;
    }
    const target = selectedNotePath;
    const seq = ++previewSeq;
    const timer = setTimeout(() => {
      void call<{ title: string; text: string } | null>("notePreview", target, 28)
        .then((result) => {
          if (seq !== previewSeq) return;
          previewPath = target;
          previewData = result ?? null;
          previewMediaText = null;
        })
        .catch(() => {
          if (seq === previewSeq) previewData = null;
        });
    }, 60);
    return () => clearTimeout(timer);
  });

  function onKeydown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "p") {
      event.preventDefault();
      togglePreview();
      return;
    }
    switch (event.key) {
      case "ArrowDown":
        move(1);
        break;
      case "ArrowUp":
        move(-1);
        break;
      case "PageDown":
        move(8);
        break;
      case "PageUp":
        move(-8);
        break;
      case "Enter":
        if (event.isComposing) return;
        if (event.shiftKey) createNote(event.ctrlKey);
        else void activate(rows[selected], event.ctrlKey);
        break;
      default:
        return;
    }
    event.preventDefault();
    event.stopPropagation();
  }

  function folderOf(path: string) {
    return dirname(path);
  }
</script>

{#snippet noteRow(hit: QuickOpenHit, isSelected: boolean)}
  {@const title = stem(hit.path)}
  {@const folder = folderOf(hit.path)}
  <span class="icon"><FileText size={16} /></span>
  <span class="main">
    {#if hit.field.kind === "title"}
      <Highlighted text={title} indices={hit.indices} />
    {:else if hit.field.kind === "path"}
      <Highlighted text={title} indices={hit.indices} offset={folder ? Array.from(folder).length + 1 : 0} />
    {:else}
      {title}<span class="secondary">{" — alias “"}<Highlighted text={hit.field.alias} indices={hit.indices} />”</span>
    {/if}
  </span>
  {#if folder}
    <span class="folder" title={folder}><bdi dir="ltr">
      {#if hit.field.kind === "path" && !isSelected}
        {#each folder.split("/") as part, index (index)}
          {#if index > 0}<span class="sep">{" / "}</span>{/if}<Highlighted
            text={part}
            indices={hit.indices}
            offset={Array.from(folder.split("/").slice(0, index).join("/")).length + (index > 0 ? 1 : 0)}
          />
        {/each}
      {:else}
        {folder.split("/").join(" / ")}
      {/if}
    </bdi></span>
  {/if}
{/snippet}

{#snippet rowView(row: Row, index: number)}
  {@const isSelected = index === selected}
  <div
    class="row"
    class:selected={isSelected}
    role="option"
    tabindex="-1"
    aria-selected={isSelected}
    id="qo-row-{index}"
    data-row={index}
    onpointermove={() => (selected = index)}
    onpointerdown={(event) => event.preventDefault()}
    onclick={(event) => void activate(row, event.ctrlKey)}
    onkeydown={() => {}}
  >
    {#if row.kind === "note"}
      {@render noteRow(row.hit, isSelected)}
    {:else if row.kind === "heading"}
      <span class="icon"><Hash size={15} /></span>
      <span class="main">
        <span class="h-lvl">H{row.hit.level}</span>
        <Highlighted text={row.hit.heading} indices={row.hit.indices} />
      </span>
      <span class="folder" title={row.hit.path}><bdi dir="ltr">{row.hit.title}</bdi></span>
    {:else if row.kind === "media"}
      <span class="icon">
        {#if row.hit.kind === "pdf"}<FileText size={15} />{:else}<Image size={15} />{/if}
      </span>
      <span class="main">
        <span class="media-pill" class:pdf={row.hit.kind === "pdf"}>{row.hit.kind.toUpperCase()}</span>
        <Highlighted text={row.hit.name} indices={row.hit.indices} />
      </span>
      {#if dirname(row.hit.path)}
        <span class="folder" title={row.hit.path}><bdi dir="ltr">{dirname(row.hit.path).split("/").join(" / ")}</bdi></span>
      {/if}
    {:else if row.kind === "create"}
      <span class="icon"><Plus size={16} /></span>
      <span class="main create">Create note “{row.name}”</span>
      <span class="hint">Shift+↵</span>
    {:else}
      <span class="icon">
        {#if row.command.checked?.()}<Check size={16} />{:else}<ChevronsRight size={16} />{/if}
      </span>
      <span class="main command"><Highlighted text={row.command.title} indices={row.indices} /></span>
      {#if row.command.shortcut}<span class="hint">{row.command.shortcut}</span>{/if}
    {/if}
  </div>
{/snippet}

<Modal width={showPreview ? 880 : 600} placement="top" closeOnBackdrop label={pick ? pick.title : "Quick Open"} panelClass="quick-open" onclose={close}>
  <div class="search">
    <Search size={18} />
    {#if commandMode}
      <span class="mode-badge">Commands</span>
    {:else if headingMode}
      <span class="mode-badge">Headings</span>
    {:else if tagMode}
      <span class="mode-badge">Tags</span>
    {/if}
    <input
      bind:this={input}
      bind:value={query}
      data-autofocus
      placeholder={pick ? pick.title : "Find a note, PDF/image, #tag, ##heading, or > command"}
      spellcheck="false"
      autocomplete="off"
      role="combobox"
      aria-expanded="true"
      aria-controls="qo-list"
      aria-activedescendant={rows.length ? `qo-row-${selected}` : undefined}
      oninput={onInput}
      onkeydown={onKeydown}
    />
    <button
      class="icon-button preview-toggle"
      class:active={showPreview}
      title="Toggle live preview (Ctrl+P)"
      aria-label="Toggle live preview"
      aria-pressed={showPreview}
      onpointerdown={(event) => event.preventDefault()}
      onclick={togglePreview}
    >
      <PanelRight size={15} />
    </button>
    <span class="keycap">esc</span>
  </div>

  <div class="body-split" class:with-preview={showPreview}>
    <div class="results" id="qo-list" role="listbox" aria-label="Results" bind:this={list}>
      {#if sections.notes.length > 0}
        <div class="section-label label">{trimmed === "" ? "Recent" : "Notes"}</div>
        {#each sections.notes as row, index (row.key)}
          {@render rowView(row, index)}
        {/each}
      {/if}
      {#if sections.headings.length > 0}
        <div class="section-label label">Headings</div>
        {#each sections.headings as row, offset (row.key)}
          {@render rowView(row, sections.notes.length + offset)}
        {/each}
      {/if}
      {#if sections.media.length > 0}
        <div class="section-label label">PDFs &amp; Images</div>
        {#each sections.media as row, offset (row.key)}
          {@render rowView(row, sections.notes.length + sections.headings.length + offset)}
        {/each}
      {/if}
      {#if sections.commands.length > 0}
        <div class="section-label label">Commands</div>
        {#each sections.commands as row, offset (row.key)}
          {@render rowView(row, sections.notes.length + sections.headings.length + sections.media.length + offset)}
        {/each}
      {/if}
      {#if rows.length === 0 && loaded}
        <div class="empty">{tagMode ? "No notes with that tag" : headingMode ? "No matching headings" : "No matches"}</div>
      {/if}
    </div>

    {#if showPreview}
      <aside class="preview-pane" aria-label="Preview">
        {#if selectedMedia}
          <div class="preview-head">
            <span class="preview-title">{selectedMedia.name}</span>
            {#if dirname(selectedMedia.path)}
              <span class="preview-folder">{dirname(selectedMedia.path).split("/").join(" / ")}</span>
            {/if}
          </div>
          <div class="preview-body">
            {#if selectedMedia.kind === "image"}
              <img class="preview-img" src={host.assetUrl("embed", "/" + selectedMedia.path, "")} alt={selectedMedia.name} />
            {/if}
            {#if previewMediaText && previewMediaText.trim()}
              <pre class="preview-ocr">{previewMediaText.slice(0, 2000)}</pre>
            {:else if selectedMedia.kind === "pdf"}
              <p class="preview-empty">Press Enter to open PDF in-app</p>
            {/if}
          </div>
        {:else if selectedNotePath && previewPath === selectedNotePath && previewData}
          <div class="preview-head">
            <span class="preview-title">{previewData.title}</span>
            {#if dirname(selectedNotePath)}
              <span class="preview-folder">{dirname(selectedNotePath).split("/").join(" / ")}</span>
            {/if}
          </div>
          <div class="preview-body">
            {#if previewData.text.trim()}
              <CanvasMarkdown markdown={previewData.text} />
            {:else}
              <p class="preview-empty">Empty note</p>
            {/if}
          </div>
        {:else if selectedNotePath}
          <div class="preview-empty">Loading preview…</div>
        {:else}
          <div class="preview-empty">Highlight a note to preview it</div>
        {/if}
      </aside>
    {/if}
  </div>

  <footer>
    <span><span class="keycap">↑↓</span> navigate</span>
    {#if pick}
      <span><span class="keycap">↵</span> choose</span>
      <span class="spacer"></span>
      <span><span class="keycap">Ctrl+P</span> preview</span>
    {:else}
      <span><span class="keycap">↵</span> open</span>
      <span><span class="keycap">Ctrl+↵</span> new tab</span>
      <span><span class="keycap">Shift+↵</span> create</span>
      <span><span class="keycap">Ctrl+P</span> preview</span>
      <span class="spacer"></span>
      <span>#tag · ##heading · &gt; commands</span>
    {/if}
  </footer>
</Modal>

<style>
  .search {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    height: 52px;
    padding: 0 16px;
    border-bottom: 1px solid var(--ui-border);
    color: var(--ui-text-2);
  }
  .search input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ui-text);
    font-size: 17px;
    outline: none;
  }
  .search input::placeholder {
    color: var(--ui-faint);
  }
  .search .keycap {
    color: var(--ui-text-3);
  }
  .mode-badge {
    flex: none;
    height: 20px;
    padding: 0 7px;
    border-radius: 10px;
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-accent-text);
    font-size: 11px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
  }
  .body-split {
    display: flex;
    min-height: 0;
  }
  .results {
    flex: 1;
    min-width: 0;
    max-height: 420px;
    overflow-y: auto;
    padding: 6px;
    overscroll-behavior: contain;
  }
  .body-split.with-preview .results {
    flex: 0 0 54%;
  }
  .preview-pane {
    flex: 1;
    min-width: 0;
    max-height: 420px;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--ui-border);
    background: var(--ui-editor);
    overflow: hidden;
  }
  .preview-head {
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 14px 8px;
    border-bottom: 1px solid var(--ui-border);
    background: var(--ui-panel);
  }
  .preview-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--ui-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .preview-folder {
    font-size: 11px;
    color: var(--ui-text-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .preview-body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 12px 14px;
    font-size: 12.5px;
  }
  .preview-empty {
    margin: auto;
    padding: 24px 14px;
    text-align: center;
    color: var(--ui-text-3);
    font-size: 12.5px;
  }
  .preview-toggle {
    flex: none;
  }
  .label {
    padding: 8px 10px 4px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 40px;
    padding: 0 10px;
    border-radius: 8px;
    font-size: 14px;
    color: var(--ui-text);
    --match-color: var(--ui-accent-text);
    transition: background-color 0.08s ease;
  }
  .row:not(.selected):hover {
    background: var(--ui-chip);
  }
  .row.selected {
    background: rgba(var(--ui-accent-rgb), 0.18);
    color: var(--ui-strong);
    box-shadow: inset 3px 0 0 var(--ui-accent);
    --match-color: var(--ui-accent-text);
  }
  .icon {
    flex: none;
    display: inline-flex;
    width: 18px;
    justify-content: center;
    color: var(--ui-text-2);
  }
  .main {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .main.create,
  .main.command {
    color: var(--ui-body);
  }
  .secondary {
    color: var(--ui-text-2);
  }
  .folder {
    flex: 0 1 auto;
    max-width: 45%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: right;
    font-size: 12px;
    color: var(--ui-text-2);
  }
  .sep {
    color: var(--ui-text-3);
  }
  .hint {
    flex: none;
    font-size: 12px;
    color: var(--ui-text-3);
  }
  .row.selected .icon {
    color: var(--ui-accent);
  }
  .row.selected .secondary,
  .row.selected .folder,
  .row.selected .hint {
    color: var(--ui-text-2);
  }
  .row.selected .main {
    color: var(--ui-strong);
  }
  .empty {
    padding: 24px 0;
    text-align: center;
    color: var(--ui-text-3);
  }
  footer {
    flex: none;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 8px 16px;
    border-top: 1px solid var(--ui-border);
    font-size: 11px;
    color: var(--ui-text-3);
    white-space: nowrap;
  }
  footer > span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  footer .keycap {
    height: 16px;
    font-size: 10px;
  }
  .spacer {
    flex: 1;
  }
  .h-lvl,
  .media-pill {
    display: inline-flex;
    align-items: center;
    padding: 0 5px;
    margin-right: 6px;
    border-radius: 4px;
    font-size: 10px;
    font-weight: 700;
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent);
    vertical-align: middle;
  }
  .media-pill.pdf {
    background: rgba(235, 87, 87, 0.16);
    color: #ef6b6b;
  }
  .preview-img {
    max-width: 100%;
    max-height: 220px;
    border-radius: 6px;
    object-fit: contain;
    margin-bottom: 10px;
    display: block;
  }
  .preview-ocr {
    margin: 0;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: var(--hc-mono, ui-monospace, monospace);
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--ui-text-2);
  }
</style>
