<!-- The sidebar's Search mode (§9.2, UI-20…UI-23): full-text search across the
     vault, results grouped per note with highlighted snippets. -->
<script lang="ts">
  import { ArrowUpDown, Check, ChevronRight, CircleX, Clock, Copy, RefreshCw, Replace, ReplaceAll, Search } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { MAX_LINES_PER_NOTE, plainSnippet, type LineMatch, type SearchHit, type SearchOutcome } from "@core/vaultSearch";
  import { app } from "../../lib/app.svelte";
  import { call, run } from "../../lib/host";
  import { menu } from "../../lib/menu.svelte";
  import { SEARCH_SORTS, searchState as s, type NoteTimes } from "./searchState.svelte";

  const RECENT_KEY = "holocron:recentSearches";
  const FILTER_CHIPS: { label: string; insert: string; title: string }[] = [
    { label: "tag:", insert: "tag:", title: "Filter by tag" },
    { label: "path:", insert: "path:", title: "Filter by folder path" },
    { label: "type:pdf", insert: "type:pdf ", title: "Search extracted text inside vault PDFs" },
    { label: "type:image", insert: "type:image ", title: "Search OCR text from vault screenshots & images" },
    { label: "[prop:]", insert: "[status:]", title: "Filter by frontmatter property" },
    { label: "task:", insert: "task-todo:", title: "Search open tasks" },
  ];

  function mediaBadge(path: string): "PDF" | "OCR" | null {
    const ext = path.split(".").pop()?.toLowerCase() ?? "";
    if (ext === "pdf") return "PDF";
    if (["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "avif"].includes(ext)) return "OCR";
    return null;
  }

  let copiedPath = $state<string | null>(null);
  async function copyHitOcr(event: MouseEvent, path: string) {
    event.stopPropagation();
    try {
      const txt = await call<string | null>("getAttachmentText", path);
      if (txt?.trim()) {
        await navigator.clipboard.writeText(txt.trim());
        copiedPath = path;
        setTimeout(() => {
          if (copiedPath === path) copiedPath = null;
        }, 1500);
      }
    } catch {}
  }

  // Render search hits in chunks so 200-hit queries keep the sidebar locked at 120fps.
  let visibleLimit = $state(60);
  $effect(() => {
    void outcome.hits;
    visibleLimit = 60;
  });
  const visibleHits = $derived(s.sortedHits.slice(0, visibleLimit));
  function onResultsScroll(event: Event) {
    const el = event.currentTarget as HTMLElement;
    if (visibleLimit < s.sortedHits.length && el.scrollTop + el.clientHeight >= el.scrollHeight - 240) {
      visibleLimit = Math.min(s.sortedHits.length, visibleLimit + 60);
    }
  }

  function loadRecent(): string[] {
    try {
      const parsed = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
      return Array.isArray(parsed) ? parsed.filter((v): v is string => typeof v === "string").slice(0, 6) : [];
    } catch {
      return [];
    }
  }
  let recentSearches = $state<string[]>(loadRecent());

  function rememberSearch(query: string) {
    const clean = query.trim();
    if (clean.length < 2) return;
    const next = [clean, ...recentSearches.filter((q) => q !== clean)].slice(0, 6);
    recentSearches = next;
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(next));
    } catch {}
  }

  function clearRecent() {
    recentSearches = [];
    try {
      localStorage.removeItem(RECENT_KEY);
    } catch {}
  }

  function insertFilter(token: string) {
    const existing = app.searchText;
    const sep = existing && !existing.endsWith(" ") ? " " : "";
    app.searchText = existing + sep + token;
    field?.focus();
  }

  const help: [string, string][] = [
    ["kyber crystal", "notes with both words"],
    ['"red shift"', "an exact phrase"],
    ["-ilum", "leave out a word"],
    ["kyber OR saber", "either word"],
    ["line:(red shift)", "both words on one line"],
    ["section:(ilum caves)", "both under one heading"],
    ["task-todo:attune", "open tasks with a word"],
    ["[status:active]", "a property value"],
    ["tag:lore", "notes with a tag"],
    ["path:Daily", "notes in a folder"],
    ["file:log", "notes by name"],
    ["type:pdf invoice", "matches inside vault PDFs"],
    ["type:image error", "OCR matches inside screenshots"],
  ];

  let field = $state<HTMLInputElement>();
  let focused = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let request = 0;
  let last: { text: string; matchCase: boolean; useRegex: boolean; revision: number; root: string } | null = null;

  const isEmpty = $derived(app.searchText.trim() === "");
  const revision = $derived(app.vault?.indexRevision ?? 0);
  const root = $derived(app.vault?.root ?? "");
  const outcome = $derived(s.outcome);

  const summary = $derived.by(() => {
    if (outcome.error) return outcome.error;
    if (isEmpty) return null;
    if (s.isSearching && outcome.hits.length === 0) return "Searching…";
    if (outcome.hits.length === 0) return "No results";
    const count = outcome.hits.length;
    const notes = count === 1 ? "1 note" : `${count.toLocaleString()}${outcome.truncated ? "+" : ""} notes`;
    const matches = outcome.totalMatches === 1 ? "1 match" : `${outcome.totalMatches.toLocaleString()} matches`;
    return `${matches} in ${notes}`;
  });

  // Typing waits 150 ms, toggles apply at once, note changes re-run after 250 ms (SRCH-04).
  $effect(() => {
    const next = { text: app.searchText, matchCase: s.matchCase, useRegex: s.useRegex, revision, root };
    untrack(() => {
      let delay = 0;
      if (last && last.root === next.root) {
        if (next.text !== last.text) delay = 150;
        else if (next.matchCase !== last.matchCase || next.useRegex !== last.useRegex) delay = 0;
        else if (next.revision !== last.revision) delay = 250;
      }
      last = next;
      schedule(delay);
    });
  });

  $effect(() => () => clearTimeout(timer));

  // Focused when shown and on every Ctrl+Shift+F (UI-20).
  $effect(() => {
    void app.searchFocusRequest;
    untrack(() => {
      field?.focus();
      field?.select();
    });
  });

  function schedule(delay: number) {
    clearTimeout(timer);
    const query = app.searchText;
    if (query.trim() === "") {
      request++;
      s.isSearching = false;
      s.outcome = { hits: [], totalMatches: 0, truncated: false };
      return;
    }
    s.isSearching = true;
    timer = setTimeout(() => void runSearch(query), delay);
  }

  async function runSearch(query: string) {
    const id = ++request;
    try {
      const result = await call<SearchOutcome | undefined>("search", query, s.matchCase, s.useRegex);
      if (id !== request) return;
      s.outcome = result ?? { hits: [], totalMatches: 0, truncated: false };
      if (s.outcome.hits.length > 0) rememberSearch(query);
    } catch (error) {
      if (id !== request) return;
      s.outcome = { hits: [], totalMatches: 0, truncated: false, error: error instanceof Error ? error.message : String(error) };
    }
    s.isSearching = false;
  }

  function reveal(hit: SearchHit, line: LineMatch | undefined) {
    if (!line) {
      run("open", hit.path, false);
      return;
    }
    const range = line.ranges[0];
    const from = range?.location ?? 0;
    run("reveal", hit.path, line.line, from, from + (range?.length ?? 0));
  }

  // ---- Sort (SRCH-12) ----
  // The time sorts need file times, which main gathers for the listed notes.
  let timesRequest = 0;
  $effect(() => {
    const paths = outcome.hits.map((hit) => hit.path);
    const wantsTimes = s.sort === "modified" || s.sort === "created";
    untrack(() => {
      if (!wantsTimes || paths.length === 0) return;
      const id = ++timesRequest;
      call<Record<string, NoteTimes> | undefined>("noteTimes", paths)
        .then((times) => {
          if (id === timesRequest && times) s.times = times;
        })
        .catch((error: unknown) => console.error("[noteTimes]", error));
    });
  });

  function openSortMenu(event: MouseEvent) {
    event.stopPropagation();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    menu.open(
      SEARCH_SORTS.map(({ value, label }) => ({ label, checked: s.sort === value, run: () => (s.sort = value) })),
      rect.left,
      rect.bottom + 2,
    );
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      const hit = s.sortedHits[0];
      if (hit) reveal(hit, hit.lines[0]);
    } else if (event.key === "Escape" && app.searchText) {
      event.preventDefault();
      app.searchText = "";
    }
  }

  function clear() {
    app.searchText = "";
    field?.focus();
  }

  // ---- Replace (SRCH-10) ----
  let replaceField = $state<HTMLInputElement>();
  /** "Replace All" was clicked: the button asks once more before changing notes. */
  let confirmingAll = $state(false);
  let replacing = $state(false);
  /** Only a text query (terms or a pattern) can be replaced; filters alone just pick notes. */
  const canReplace = $derived(!isEmpty && outcome.totalMatches > 0 && !outcome.error && !s.isSearching);
  const replaceSummary = $derived.by(() => {
    const matches = outcome.totalMatches === 1 ? "1 match" : `${outcome.totalMatches.toLocaleString()} matches`;
    const notes = outcome.hits.length === 1 ? "1 note" : `${outcome.hits.length.toLocaleString()}${outcome.truncated ? "+" : ""} notes`;
    return `Replace ${matches} in ${notes}?`;
  });

  $effect(() => {
    // A new query or replacement cancels a pending confirmation.
    void app.searchText;
    void s.replacement;
    confirmingAll = false;
  });

  function toggleReplace() {
    s.replaceOpen = !s.replaceOpen;
    confirmingAll = false;
    if (s.replaceOpen) setTimeout(() => replaceField?.focus(), 0);
  }

  async function replaceAll() {
    if (!canReplace || replacing) return;
    if (!confirmingAll) {
      confirmingAll = true;
      return;
    }
    confirmingAll = false;
    await replaceIn(null);
  }

  async function replaceIn(path: string | null) {
    replacing = true;
    try {
      await call("replaceInVault", app.searchText, s.replacement, s.matchCase, s.useRegex, path);
    } finally {
      replacing = false;
    }
  }

  function onReplaceKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      void replaceAll();
    } else if (event.key === "Escape") {
      event.preventDefault();
      if (confirmingAll) confirmingAll = false;
      else toggleReplace();
    }
  }

  function toggle(hit: SearchHit) {
    if (s.collapsed.has(hit.path)) s.collapsed.delete(hit.path);
    else s.collapsed.add(hit.path);
  }

  function toggleAll() {
    if (s.collapsed.size === 0) for (const hit of outcome.hits) s.collapsed.add(hit.path);
    else s.collapsed.clear();
  }

  function segments(line: LineMatch) {
    const { text, ranges } = plainSnippet(line.text, line.ranges);
    const parts: { text: string; match: boolean }[] = [];
    let cursor = 0;
    for (const range of ranges) {
      if (range.location > cursor) parts.push({ text: text.slice(cursor, range.location), match: false });
      parts.push({ text: text.slice(range.location, range.location + range.length), match: true });
      cursor = range.location + range.length;
    }
    if (cursor < text.length) parts.push({ text: text.slice(cursor), match: false });
    return parts;
  }
</script>

<div class="search-panel pane-enter">
  <div class="field" class:focused>
    <Search size={14} />
    <input
      bind:this={field}
      bind:value={app.searchText}
      type="text"
      placeholder="Search vault"
      aria-label="Search vault"
      spellcheck="false"
      onkeydown={onKeydown}
      onfocus={() => (focused = true)}
      onblur={() => (focused = false)}
    />
    {#if app.searchText}
      <button class="clear" title="Clear search" aria-label="Clear search" onclick={clear}>
        <CircleX size={14} />
      </button>
    {/if}
  </div>
  <div class="search-options" role="group" aria-label="Search options">
    <span>Options</span>
    <button class="option" class:on={s.matchCase} title="Match case" aria-label="Match case" aria-pressed={s.matchCase} onclick={() => (s.matchCase = !s.matchCase)}>Aa</button>
    <button class="option" class:on={s.useRegex} title="Regular expression" aria-label="Regular expression" aria-pressed={s.useRegex} onclick={() => (s.useRegex = !s.useRegex)}>.*</button>
    <button class="option icon" class:on={s.replaceOpen} title="Replace" aria-label="Replace" aria-pressed={s.replaceOpen} onclick={toggleReplace}>
      <Replace size={14} strokeWidth={2} />
    </button>
    <button class="option icon" class:on={s.sort !== "relevance"} title="Sort results" aria-label="Sort results" aria-haspopup="menu" onclick={openSortMenu}>
      <ArrowUpDown size={14} strokeWidth={2} />
    </button>
  </div>
  <div class="filter-chips" role="group" aria-label="Quick search filters">
    {#each FILTER_CHIPS as chip (chip.label)}
      <button class="filter-chip" title={chip.title} onclick={() => insertFilter(chip.insert)}>{chip.label}</button>
    {/each}
  </div>

  {#if s.replaceOpen}
    <div class="replace">
      <div class="field replace-field">
        <ReplaceAll size={14} />
        <input
          bind:this={replaceField}
          bind:value={s.replacement}
          type="text"
          placeholder="Replace with"
          aria-label="Replace with"
          spellcheck="false"
          onkeydown={onReplaceKeydown}
        />
      </div>
      {#if confirmingAll}
        <div class="confirm" role="group" aria-label="Confirm replace all">
          <span>{replaceSummary}</span>
          <button class="button small" onclick={() => (confirmingAll = false)}>Cancel</button>
          <button class="button small primary" onclick={replaceAll}>Replace</button>
        </div>
      {:else}
        <div class="confirm">
          <span class="replace-hint">
            {#if s.useRegex}$1, $& and $$ work in the replacement.{:else}Each match becomes the text above; filters only pick notes.{/if}
          </span>
          <button class="button small primary" disabled={!canReplace || replacing} title="Replace every match in the notes listed (Enter)" onclick={replaceAll}>Replace All</button>
        </div>
      {/if}
    </div>
  {/if}

  {#if summary}
    <div class="summary">
      <span class:error={Boolean(outcome.error)}>{summary}</span>
      {#if outcome.hits.length && !isEmpty}
        <button class="link" title="Copy the results as markdown" onclick={() => s.copyResults()}>Copy results</button>
        <button class="link" onclick={toggleAll}>{s.collapsed.size === 0 ? "Collapse All" : "Expand All"}</button>
      {/if}
    </div>
  {/if}

  {#if isEmpty}
    {#if recentSearches.length > 0}
      <div class="recent-searches">
        <div class="recent-head">
          <span class="section-label">Recent</span>
          <button class="link" onclick={clearRecent}>Clear</button>
        </div>
        <div class="recent-list">
          {#each recentSearches as item (item)}
            <button
              class="recent-pill"
              title="Search “{item}”"
              onclick={() => {
                app.searchText = item;
                field?.focus();
              }}
            >
              <Clock size={11} />
              <span>{item}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}
    <dl class="help">
      {#each help.slice(0, 3) as [example, meaning] (example)}
        <dt>{example}</dt>
        <dd>{meaning}</dd>
      {/each}
    </dl>
    <details class="syntax-help">
      <summary>Search syntax</summary>
      <dl class="help">
        {#each help.slice(3) as [example, meaning] (example)}
          <dt>{example}</dt><dd>{meaning}</dd>
        {/each}
      </dl>
    </details>
    {#if app.vault}
      <div class="media-index-bar">
        <span>
          {#if app.vault.isIndexingMedia}
            Indexing PDFs & screenshots locally…
          {:else}
            {app.vault.mediaIndexedCount ?? 0} local PDFs/screenshots indexed
          {/if}
        </span>
        <button class="link" title="Re-scan vault PDFs and images locally" disabled={Boolean(app.vault.isIndexingMedia)} onclick={() => run("reIndexMedia")}>
          <RefreshCw size={11} /> Re-index
        </button>
      </div>
    {/if}
  {:else}
    <div class="results" class:stale={s.isSearching} onscroll={onResultsScroll}>
      {#each visibleHits as hit (hit.path)}
        {@const open = !s.collapsed.has(hit.path)}
        {@const badge = mediaBadge(hit.path)}
        <div class="hit">
          <div class="hit-header">
            <button class="disclosure" class:open aria-label={open ? "Collapse" : "Expand"} aria-expanded={open} onclick={() => toggle(hit)}>
              <ChevronRight size={13} strokeWidth={2.25} />
            </button>
            <button class="hit-title" title={hit.path} onclick={() => reveal(hit, hit.lines[0])}>
              {#if badge}<span class="media-badge" class:pdf={badge === "PDF"}>{badge}</span>{/if}
              <span class="title">{hit.title}</span>
              {#if hit.matchCount > 0}<span class="count-chip">{hit.matchCount.toLocaleString()}</span>{/if}
            </button>
            {#if badge}
              <button class="replace-one" title="Copy extracted / OCR text" aria-label="Copy extracted text for {hit.title}" onclick={(e) => void copyHitOcr(e, hit.path)}>
                {#if copiedPath === hit.path}<Check size={12} />{:else}<Copy size={12} />{/if}
              </button>
            {:else if s.replaceOpen && hit.matchCount > 0}
              <button class="replace-one" title="Replace in this note" aria-label="Replace in “{hit.title}”" disabled={replacing} onclick={() => replaceIn(hit.path)}>
                <Replace size={13} strokeWidth={2} />
              </button>
            {/if}
          </div>
          {#if open}
            {#each hit.lines as line (line.line)}
              <button class="line" title="Line {line.line}" onclick={() => reveal(hit, line)}>
                <span class="snippet">{#each segments(line) as part, i (i)}{#if part.match}<mark>{part.text}</mark>{:else}{part.text}{/if}{/each}</span>
              </button>
            {/each}
            {#if hit.lines.length < hit.matchCount && hit.lines.length >= MAX_LINES_PER_NOTE}
              <div class="more">More matches in this note</div>
            {/if}
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .search-panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 32px;
    margin: 0 10px 6px;
    padding: 0 4px 0 9px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: var(--ui-chip);
    color: var(--ui-text-3);
    transition:
      border-color 0.12s,
      box-shadow 0.12s;
  }
  .filter-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 0 10px 6px;
  }
  .filter-chip {
    height: 20px;
    padding: 0 7px;
    border: 1px solid var(--ui-border);
    border-radius: 10px;
    background: transparent;
    color: var(--ui-text-3);
    font-family: var(--hc-mono, ui-monospace, Consolas, monospace);
    font-size: 10.5px;
    transition: background-color 0.1s, color 0.1s, border-color 0.1s;
  }
  .filter-chip:hover {
    background: var(--ui-chip);
    border-color: var(--ui-strong-border);
    color: var(--ui-text);
  }
  .recent-searches {
    padding: 4px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .recent-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .recent-list {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .recent-pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    height: 23px;
    padding: 0 8px;
    border: 1px solid var(--ui-border);
    border-radius: 12px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
    font-size: 11.5px;
    transition: background-color 0.1s, color 0.1s, border-color 0.1s;
  }
  .recent-pill:hover {
    border-color: var(--ui-strong-border);
    color: var(--ui-text);
  }
  .recent-pill span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .field.focused {
    border-color: rgba(var(--ui-accent-rgb), 0.6);
    box-shadow: 0 0 0 3px rgba(var(--ui-accent-rgb), 0.14);
  }
  .field :global(svg) {
    flex: none;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ui-text);
    font-size: 13px;
    outline: none;
  }
  input::placeholder {
    color: var(--ui-text-3);
  }
  .clear {
    display: inline-flex;
    padding: 2px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--ui-text-3);
  }
  .clear:hover {
    color: var(--ui-text);
  }
  .option {
    flex: none;
    width: 24px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--ui-text-2);
    font-family: "Cascadia Mono", Consolas, ui-monospace, monospace;
    font-size: 11px;
    font-weight: 600;
  }
  .option:hover:not(.on) {
    background: color-mix(in srgb, var(--ui-strong-border) 55%, transparent);
    color: var(--ui-text);
  }
  .option.on {
    background: var(--ui-fill);
    color: #fff;
  }
  .option.icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .replace {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: -2px 0 6px;
  }
  .replace-field {
    margin-bottom: 0;
  }
  .confirm {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    margin: 0 10px;
    font-size: 12px;
    color: var(--ui-text-2);
  }
  .confirm span {
    flex: 1;
    min-width: 0;
  }
  .replace-hint {
    font-size: 11px;
    color: var(--ui-text-3);
    line-height: 1.35;
  }
  .button.small {
    height: 24px;
    padding: 0 10px;
    font-size: 12px;
  }
  .replace-one {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 22px;
    margin-right: 2px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--ui-text-3);
    opacity: 0;
  }
  .hit-header:hover .replace-one,
  .replace-one:focus-visible {
    opacity: 1;
  }
  .replace-one:hover:not(:disabled) {
    background: color-mix(in srgb, var(--ui-strong-border) 55%, transparent);
    color: var(--ui-text);
  }
  .summary {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 20px;
    padding: 0 14px 4px;
    font-size: 11px;
    color: var(--ui-text-3);
  }
  .summary .error {
    color: var(--ui-warning);
  }
  .link {
    flex: none;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ui-accent-text);
    font-size: 11px;
  }
  .link:hover {
    text-decoration: underline;
  }
  .help {
    display: grid;
    grid-template-columns: 1fr;
    gap: 6px 8px;
    margin: 0;
    padding: 8px 16px 0;
    font-size: 12px;
    line-height: 1.5;
  }
  .help dt {
    color: var(--ui-accent-text);
    font-family: "Cascadia Mono", Consolas, ui-monospace, monospace;
    overflow-wrap: anywhere;
  }
  .help dd {
    margin: -5px 0 8px;
    color: var(--ui-text-3);
  }
  .search-options { display: flex; align-items: center; gap: 6px; margin: 0 12px 12px; }
  .search-options > span { flex: 1; color: var(--ui-text-2); font-size: 12px; }
  .search-options .option { width: 28px; height: 28px; }
  .syntax-help { margin: 12px 0; overflow-y: auto; }
  .syntax-help summary { margin: 0 16px; color: var(--ui-text-2); font-size: 12px; cursor: pointer; }
  .results {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 0 8px;
    transition: opacity 0.15s;
  }
  .results.stale {
    opacity: 0.75;
  }
  .hit {
    display: flex;
    flex-direction: column;
    gap: 1px;
    margin-bottom: 2px;
  }
  .hit-header {
    display: flex;
    align-items: center;
    height: 26px;
    margin: 0 6px;
    border-radius: 6px;
  }
  .hit-header:hover {
    background: color-mix(in srgb, var(--ui-chip) 75%, transparent);
  }
  .disclosure {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 26px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ui-text-3);
  }
  .disclosure :global(svg) {
    transition: transform 0.12s ease-out;
  }
  .disclosure.open :global(svg) {
    transform: rotate(90deg);
  }
  .hit-title {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    padding: 0 8px 0 0;
    border: 0;
    background: transparent;
    text-align: left;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ui-text);
    font-size: 13px;
    font-weight: 500;
  }
  .count-chip {
    flex: none;
  }
  .line {
    display: block;
    margin: 0 6px;
    padding: 3px 8px 3px 28px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text-2);
    font-size: 12px;
    line-height: 1.45;
    text-align: left;
    width: calc(100% - 12px);
  }
  .line:hover {
    background: color-mix(in srgb, var(--ui-chip) 75%, transparent);
    color: var(--ui-text);
  }
  .snippet {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
  }
  mark {
    padding: 0 1px;
    border-radius: 3px;
    background: rgba(var(--ui-accent-rgb), 0.28);
    color: var(--ui-text);
    font-weight: 600;
  }
  .more {
    padding: 2px 14px 4px 34px;
    font-size: 11px;
    color: var(--ui-text-3);
  }
  .media-badge {
    flex: none;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 9.5px;
    font-weight: 700;
    letter-spacing: 0.03em;
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-accent);
  }
  .media-badge.pdf {
    background: rgba(235, 87, 87, 0.16);
    color: #ef6b6b;
  }
  .media-index-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    margin: 12px 10px 8px;
    padding: 7px 9px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--ui-chip) 65%, transparent);
    font-size: 11px;
    color: var(--ui-text-3);
  }
  .media-index-bar .link {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
</style>
