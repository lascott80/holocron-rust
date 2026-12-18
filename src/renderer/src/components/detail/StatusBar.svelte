<!-- The status bar (UI-07): save status (SAV-06) on the left; word count
     (click for stats, UI-32), cursor position and the view-mode menu on the right. -->
<script lang="ts">
  import { ChevronDown, Target } from "@lucide/svelte";
  import type { EditorMode } from "@shared/settings";
  import Popover from "./Popover.svelte";
  import { app } from "../../lib/app.svelte";
  import { editor, run } from "../../lib/host";
  import { menu } from "../../lib/menu.svelte";

  const modes: { mode: EditorMode; title: string }[] = [
    { mode: "livePreview", title: "Live Preview" },
    { mode: "source", title: "Source Mode" },
    { mode: "reading", title: "Reading View" },
  ];

  const doc = $derived(app.doc);
  const fmt = (n: number) => n.toLocaleString();
  /** A canvas is showing (UI-45): "N cards · N connections" replaces the note's status and counts. */
  const canvas = $derived(app.vault?.canvas ?? null);
  /** A base is showing (UI-46): "N notes" replaces the note's counts. */
  const base = $derived(app.vault?.base ?? null);
  const baseLabel = $derived(app.baseStats ? `${fmt(app.baseStats.rows)} ${app.baseStats.rows === 1 ? "note" : "notes"}` : "");
  const canvasLabel = $derived.by(() => {
    const stats = app.canvasStats;
    if (!stats) return "";
    const count = (n: number, noun: string) => `${fmt(n)} ${noun}${n === 1 ? "" : "s"}`;
    return `${count(stats.cards, "card")} · ${count(stats.connections, "connection")}`;
  });

  const status = $derived.by((): { text: string; tone: "error" | "warning" | "neutral" | "synced" } => {
    if (!doc) return { text: "", tone: "neutral" };
    if (doc.saveError) return { text: `Couldn’t save: ${doc.saveError}`, tone: "error" };
    if (doc.hasConflict) return { text: "Changed on disk — choose a version", tone: "warning" };
    if (doc.isMissing) return { text: "Not on disk", tone: "warning" };
    if (doc.isDirty) return { text: "Editing…", tone: "neutral" };
    const sync = doc.lastSyncEvent;
    if (sync && sync.date >= (doc.lastSaved ?? 0)) {
      return { text: sync.kind === "merged" ? "Merged changes from disk" : "Updated from disk", tone: "synced" };
    }
    return { text: "Saved to disk", tone: "synced" };
  });

  const statusHelp = $derived.by(() => {
    if (!doc) return "";
    if (doc.saveError) return doc.saveError;
    if (doc.lastSaved === null) return "Not saved in this session yet";
    const saved = new Date(doc.lastSaved);
    const time = saved.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    const isToday = saved.toDateString() === new Date().toDateString();
    const date = saved.toLocaleDateString([], { month: "short", day: "numeric", year: "numeric" });
    return `Last saved at ${isToday ? time : `${date}, ${time}`}`;
  });

  // Counts (UI-32): zero-allocation word scan, debounced during continuous typing.
  function countWords(text: string): number {
    let count = 0;
    let inWord = false;
    for (let i = 0; i < text.length; i++) {
      const code = text.charCodeAt(i);
      const space = code <= 32 ? code === 32 || (code >= 9 && code <= 13) : code >= 128 && /\s/u.test(text[i]!);
      if (space) inWord = false;
      else if (!inWord) {
        inWord = true;
        count++;
      }
    }
    return count;
  }
  let words = $state(0);
  let lastDocPath: string | null = null;
  $effect(() => {
    const text = app.text;
    const currentPath = doc?.path ?? null;
    if (currentPath !== lastDocPath) {
      lastDocPath = currentPath;
      words = countWords(text);
      return;
    }
    const timer = setTimeout(() => {
      words = countWords(text);
    }, 150);
    return () => clearTimeout(timer);
  });
  const selectedWords = $derived(app.cursor.selectedWords);
  const selectedCharacters = $derived(app.cursor.selectedCharacters);
  const wordLabel = $derived(
    selectedWords > 0 ? `${fmt(selectedWords)} of ${fmt(words)} words` : words === 1 ? "1 word" : `${fmt(words)} words`,
  );
  let statsButton = $state<HTMLButtonElement>();
  let statsOpen = $state(false);
  let gotoButton = $state<HTMLButtonElement>();
  let gotoOpen = $state(false);
  let gotoInput = $state("");
  const wordGoal = $derived(app.settings.wordGoal);
  const goalPct = $derived(wordGoal > 0 ? Math.min(100, Math.round((words / wordGoal) * 100)) : 0);
  const totalLines = $derived(app.text ? app.text.split("\n").length : 1);

  $effect(() => {
    if (!doc) {
      statsOpen = false;
      gotoOpen = false;
    }
  });

  function openGoto() {
    gotoInput = String(app.cursor.line);
    gotoOpen = !gotoOpen;
  }

  function submitGoto(event: SubmitEvent) {
    event.preventDefault();
    const target = Number.parseInt(gotoInput.trim(), 10);
    if (!Number.isFinite(target) || target < 1) return;
    gotoOpen = false;
    editor()?.scrollToLine(Math.min(target, totalLines));
  }

  function setGoal(raw: string) {
    const parsed = Number.parseInt(raw.trim(), 10);
    const next = Number.isFinite(parsed) && parsed > 0 ? Math.min(100000, parsed) : 0;
    if (next !== app.settings.wordGoal) app.setSetting("wordGoal", next);
  }
  const stats = $derived.by(() => {
    if (!statsOpen) return [];
    const text = app.text;
    const minutes = words / 230;
    const rows: [string, string][] = [
      ["Words", fmt(words)],
      ["Characters", fmt([...text].length)],
      ["Without spaces", fmt([...text.replace(/\s/g, "")].length)],
      ["Paragraphs", fmt(text.split(/\r?\n\s*\r?\n/).filter((block) => block.trim()).length)],
      ["Reading time", minutes < 1 ? "Under a minute" : `${Math.ceil(minutes)} min`],
    ];
    return rows;
  });

  // View mode menu
  /** The focused pane's mode (UI-40): another pane's own mode, or the setting for the primary pane and stacked tabs. */
  const paneId = $derived(app.pane !== "main" && !app.pane.startsWith("tab:") ? app.pane : null);
  const currentMode = $derived.by((): EditorMode => {
    const mode = app.paneMode(app.pane);
    return mode === "live" ? "livePreview" : mode;
  });
  const modeTitle = $derived(modes.find((m) => m.mode === currentMode)?.title ?? "Live Preview");
  function setMode(mode: EditorMode) {
    if (paneId) run("setPaneMode", paneId, mode === "livePreview" ? "live" : mode);
    else app.setSetting("editorMode", mode);
  }
  let modeButton = $state<HTMLButtonElement>();
  let modeOpen = $state(false);

  function openModeMenu() {
    if (modeOpen) {
      menu.close();
      return;
    }
    if (!modeButton) return;
    modeOpen = true;
    const rect = modeButton.getBoundingClientRect();
    // Opens upwards, right-aligned (3 rows + padding); PopupMenu keeps it on screen.
    menu.open(
      modes.map(({ mode, title }) => ({
        label: title,
        checked: currentMode === mode,
        run: () => setMode(mode),
      })),
      rect.right - 220,
      rect.top - 4 - (modes.length * 28 + 10),
      { onClose: () => (modeOpen = false) },
    );
  }
</script>

<footer class="status-bar">
  {#if doc}
    <div class="save-status tone-{status.tone}" title={statusHelp}>
      <span class="dot"></span>
      <span class="status-text">{status.text}</span>
    </div>
    <div class="spacer"></div>
    <button
      class="status-button"
      class:open={statsOpen}
      title="Word count — click for statistics and word goal"
      aria-haspopup="dialog"
      aria-expanded={statsOpen}
      bind:this={statsButton}
      onclick={() => (statsOpen = !statsOpen)}
    >
      <span>{wordLabel}</span>
      {#if wordGoal > 0}
        <span class="goal-chip" class:met={words >= wordGoal} title="{fmt(words)} / {fmt(wordGoal)} words ({goalPct}%)">
          <span class="goal-track"><span class="goal-fill" style:width="{goalPct}%"></span></span>
          <span>{goalPct}%</span>
        </span>
      {/if}
    </button>
    <button
      class="status-button position"
      class:open={gotoOpen}
      title="Click to jump to a line"
      aria-haspopup="dialog"
      aria-expanded={gotoOpen}
      bind:this={gotoButton}
      onclick={openGoto}
    >
      Ln {fmt(app.cursor.line)}, Col {fmt(app.cursor.column)}
    </button>
  {:else if canvas}
    <span class="canvas-counts" title="Cards and connections in this canvas">{canvasLabel}</span>
    <div class="spacer"></div>
  {:else if base}
    <span class="canvas-counts" title="Notes in this view">{baseLabel}</span>
    <div class="spacer"></div>
  {:else}
    <div class="spacer"></div>
  {/if}
  {#if !canvas && !base}
    <button
      class="status-button mode"
      class:open={modeOpen}
      title="Switch between live preview, source mode and reading view"
      aria-haspopup="menu"
      aria-expanded={modeOpen}
      data-menu-trigger
      bind:this={modeButton}
      onclick={openModeMenu}
    >
      {modeTitle}
      <ChevronDown size={11} strokeWidth={2.2} />
    </button>
  {/if}
</footer>

{#if statsOpen}
  <Popover anchor={statsButton} placement="above" align="end" label="Note statistics" onclose={() => (statsOpen = false)}>
    <dl class="stats">
      {#each stats as [label, value] (label)}
        <dt>{label}</dt>
        <dd>{value}</dd>
      {/each}
      {#if selectedWords > 0 || selectedCharacters > 0}
        <div class="divider"></div>
        <dt>Selected words</dt>
        <dd>{fmt(selectedWords)}</dd>
        <dt>Selected characters</dt>
        <dd>{fmt(selectedCharacters)}</dd>
      {/if}
      <div class="divider"></div>
      <dt class="goal-label"><Target size={12} /> Word goal</dt>
      <dd>
        <input
          class="goal-input"
          type="number"
          min="0"
          max="100000"
          step="100"
          placeholder="Off"
          aria-label="Word count goal"
          value={wordGoal || ""}
          onchange={(event) => setGoal(event.currentTarget.value)}
        />
      </dd>
      {#if wordGoal > 0}
        <div class="goal-bar-wrap">
          <div class="goal-bar-track"><div class="goal-bar-fill" class:met={words >= wordGoal} style:width="{goalPct}%"></div></div>
          <span class="goal-bar-text">{fmt(words)} / {fmt(wordGoal)} ({goalPct}%)</span>
        </div>
      {/if}
    </dl>
  </Popover>
{/if}

{#if gotoOpen}
  <Popover anchor={gotoButton} placement="above" align="end" label="Go to line" onclose={() => (gotoOpen = false)}>
    <form class="goto-form" onsubmit={submitGoto}>
      <label class="goto-label" for="goto-line-input">Go to line (1–{fmt(totalLines)})</label>
      <div class="goto-row">
        <input
          id="goto-line-input"
          class="text-field goto-input"
          type="number"
          min="1"
          max={totalLines}
          bind:value={gotoInput}
          data-autofocus
        />
        <button class="button primary goto-go" type="submit">Jump</button>
      </div>
    </form>
  </Popover>
{/if}

<style>
  .status-bar {
    display: flex;
    align-items: center;
    gap: 14px;
    height: 28px;
    flex: none;
    padding: 0 10px 0 16px;
    border-top: 1px solid var(--ui-border);
    background: var(--ui-editor);
    color: var(--ui-text-3);
    font-size: 12px;
    white-space: nowrap;
  }
  .save-status {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .status-text {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ui-synced);
  }
  .tone-neutral .dot {
    background: var(--ui-text-3);
  }
  .tone-warning .dot {
    background: var(--ui-warning);
  }
  .tone-warning .status-text {
    color: var(--ui-warning);
  }
  .tone-error .dot {
    background: var(--ui-danger);
  }
  .tone-error .status-text {
    color: var(--ui-danger);
  }
  .spacer {
    flex: 1;
  }
  .status-button {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 6px;
    margin: 0 -6px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: inherit;
    font-size: inherit;
    font-variant-numeric: tabular-nums;
  }
  .status-button:hover,
  .status-button.open {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .status-button.mode {
    margin-right: 0;
  }
  .position {
    font-variant-numeric: tabular-nums;
  }
  .canvas-counts {
    font-variant-numeric: tabular-nums;
  }
  .stats {
    display: grid;
    grid-template-columns: auto auto;
    column-gap: 24px;
    row-gap: 6px;
    margin: 0;
    padding: 14px;
    font-size: 12px;
  }
  dt {
    color: var(--ui-text-2);
  }
  dd {
    margin: 0;
    color: var(--ui-text);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .divider {
    grid-column: 1 / -1;
    height: 1px;
    margin: 2px 0;
    background: var(--ui-border);
  }
  .goal-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: 4px;
    font-size: 11px;
    color: var(--ui-text-3);
  }
  .goal-chip.met {
    color: var(--ui-synced);
  }
  .goal-track {
    width: 34px;
    height: 4px;
    border-radius: 2px;
    background: var(--ui-chip);
    overflow: hidden;
  }
  .goal-fill {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--ui-accent);
    transition: width 0.2s ease, background-color 0.2s ease;
  }
  .goal-chip.met .goal-fill {
    background: var(--ui-synced);
  }
  .goal-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .goal-input {
    width: 72px;
    height: 24px;
    padding: 0 6px;
    border: 1px solid var(--ui-strong-border);
    border-radius: 5px;
    background: var(--ui-editor);
    color: var(--ui-text);
    font-size: 12px;
    text-align: right;
    outline: none;
  }
  .goal-input:focus {
    border-color: var(--ui-accent);
  }
  .goal-bar-wrap {
    grid-column: 1 / -1;
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 2px;
  }
  .goal-bar-track {
    height: 5px;
    border-radius: 3px;
    background: var(--ui-chip);
    overflow: hidden;
  }
  .goal-bar-fill {
    height: 100%;
    border-radius: 3px;
    background: var(--ui-accent);
    transition: width 0.2s ease, background-color 0.2s ease;
  }
  .goal-bar-fill.met {
    background: var(--ui-synced);
  }
  .goal-bar-text {
    font-size: 11px;
    color: var(--ui-text-3);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .goto-form {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    width: 210px;
  }
  .goto-label {
    font-size: 11.5px;
    font-weight: 500;
    color: var(--ui-text-2);
  }
  .goto-row {
    display: flex;
    gap: 6px;
  }
  .goto-input {
    flex: 1;
    min-width: 0;
    height: 28px;
  }
  .goto-go {
    height: 28px;
    padding: 0 10px;
  }
</style>
