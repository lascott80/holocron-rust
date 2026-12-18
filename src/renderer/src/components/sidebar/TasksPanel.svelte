<!-- The sidebar's Tasks mode (TSK-02): every open checklist item in the vault,
     grouped by note. Ticking a box toggles it in the note; clicking the text
     reveals the line. A filter box narrows by text or, with "#tag", by tag. -->
<script lang="ts">
  import { Calendar, Check, CheckCircle2, ChevronRight, ChevronsDownUp, ChevronsUpDown, CircleX, Folder, ListChecks } from "@lucide/svelte";
  import { SvelteSet } from "svelte/reactivity";
  import type { NoteTasks } from "@core/vaultIndex";
  import { plainText } from "@core/noteParser";
  import { dirname } from "@core/paths";
  import { app } from "../../lib/app.svelte";
  import { call, run } from "../../lib/host";

  type TaskWithMeta = NoteTasks["tasks"][number] & {
    label: string;
    due: string | null;
    dueKind: "overdue" | "today" | "upcoming" | null;
  };
  type DisplayNoteTasks = Omit<NoteTasks, "tasks"> & {
    folder: string;
    tasks: TaskWithMeta[];
  };
  type StatusFilter = "open" | "today" | "overdue" | "upcoming" | "important" | "partial" | "all";

  const DUE_RE = /(?:@due\((\d{4}-\d{2}-\d{2})\)|\bdue:(\d{4}-\d{2}-\d{2})\b|📅\s*(\d{4}-\d{2}-\d{2}))/i;

  function todayIso(): string {
    const d = new Date();
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, "0");
    const day = String(d.getDate()).padStart(2, "0");
    return `${y}-${m}-${day}`;
  }

  function extractDue(text: string): { due: string | null; dueKind: "overdue" | "today" | "upcoming" | null } {
    const m = DUE_RE.exec(text);
    const iso = m?.[1] ?? m?.[2] ?? m?.[3] ?? null;
    if (!iso) return { due: null, dueKind: null };
    const today = todayIso();
    if (iso < today) return { due: iso, dueKind: "overdue" };
    if (iso === today) return { due: iso, dueKind: "today" };
    return { due: iso, dueKind: "upcoming" };
  }

  let notes = $state<DisplayNoteTasks[]>([]);
  let request = 0;
  let filter = $state("");
  let statusFilter = $state<StatusFilter>("open");
  let groupByFolder = $state(false);
  const includeDone = $derived(statusFilter === "all");
  let field = $state<HTMLInputElement>();
  const collapsed = new SvelteSet<string>();

  const statusChips: { id: StatusFilter; label: string }[] = [
    { id: "open", label: "Open" },
    { id: "today", label: "Today" },
    { id: "overdue", label: "Overdue" },
    { id: "upcoming", label: "Upcoming" },
    { id: "important", label: "Important" },
    { id: "partial", label: "In progress" },
    { id: "all", label: "All" },
  ];

  const revision = $derived(app.vault?.indexRevision ?? -1);
  const root = $derived(app.vault?.root ?? "");

  /** "#tag words" → tag filter plus words; the tag goes to main, the words filter here. */
  const parsed = $derived.by(() => {
    const words: string[] = [];
    let tag: string | null = null;
    for (const token of filter.trim().split(/\s+/).filter(Boolean)) {
      if (token.startsWith("#") && token.length > 1 && tag === null) tag = token.slice(1);
      else words.push(token.toLowerCase());
    }
    return { tag, words };
  });

  let lastQueryKey = "";
  $effect(() => {
    void revision;
    const queryKey = `${root}\0${parsed.tag ?? ""}\0${includeDone ? 1 : 0}`;
    const immediate = queryKey !== lastQueryKey;
    lastQueryKey = queryKey;
    const tag = parsed.tag;
    const done = includeDone;
    const runFetch = () => {
      const id = ++request;
      call<NoteTasks[] | undefined>("allTasks", done, tag)
        .then((result) => {
          if (id === request) {
            notes = (result ?? []).map((note) => ({
              ...note,
              folder: dirname(note.path) || "Vault root",
              tasks: note.tasks.map((task) => ({
                ...task,
                label: plainText(task.text) || "(empty)",
                ...extractDue(task.text),
              })),
            }));
          }
        })
        .catch((error: unknown) => console.error("[allTasks]", error));
    };
    if (immediate) {
      runFetch();
      return;
    }
    const timer = setTimeout(runFetch, 250);
    return () => clearTimeout(timer);
  });

  const shown = $derived.by(() => {
    const words = parsed.words;
    return notes
      .map((note) => {
        const noteMatches = words.length === 0 || words.every((word) => note.title.toLowerCase().includes(word));
        const tasks = note.tasks.filter((task) => {
          if (statusFilter === "today" && (task.done || task.dueKind !== "today")) return false;
          if (statusFilter === "overdue" && (task.done || task.dueKind !== "overdue")) return false;
          if (statusFilter === "upcoming" && (task.done || task.dueKind !== "upcoming")) return false;
          if (statusFilter === "important" && task.status !== "!") return false;
          if (statusFilter === "partial" && task.status !== "/") return false;
          if (!noteMatches && !words.every((word) => task.text.toLowerCase().includes(word))) return false;
          return true;
        });
        return { ...note, tasks };
      })
      .filter((note) => note.tasks.length > 0);
  });

  const allCollapsed = $derived(shown.length > 0 && shown.every((note) => collapsed.has(note.path)));

  const groupedByFolder = $derived.by(() => {
    const map = new Map<string, DisplayNoteTasks[]>();
    for (const note of shown) {
      const list = map.get(note.folder) ?? [];
      list.push(note);
      map.set(note.folder, list);
    }
    return [...map.entries()].sort((a, b) => a[0].localeCompare(b[0]));
  });

  const displayGroups = $derived.by((): [string, DisplayNoteTasks[]][] =>
    groupByFolder ? groupedByFolder : [["", shown]],
  );

  function toggleAllCollapsed() {
    if (allCollapsed) collapsed.clear();
    else for (const note of shown) collapsed.add(note.path);
  }

  const openCount = $derived(shown.reduce((sum, note) => sum + note.tasks.filter((task) => !task.done).length, 0));
  const summary = $derived.by(() => {
    if (!app.vault) return "";
    if (shown.length === 0) return filter.trim() ? "No matching tasks" : includeDone ? "No tasks in this vault" : "Nothing left to do";
    const tasks = openCount === 1 ? "1 open task" : `${openCount.toLocaleString()} open tasks`;
    return `${tasks} in ${shown.length === 1 ? "1 note" : `${shown.length.toLocaleString()} notes`}`;
  });

  function toggle(note: NoteTasks, line: number) {
    run("toggleTask", note.path, line);
  }

  function reveal(note: NoteTasks, line: number) {
    run("reveal", note.path, line, 0, 0);
  }

  function toggleNote(path: string) {
    if (collapsed.has(path)) collapsed.delete(path);
    else collapsed.add(path);
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && filter) {
      event.preventDefault();
      filter = "";
    }
  }
</script>

<div class="tasks-panel pane-enter">
  <div class="field">
    <ListChecks size={14} />
    <input bind:this={field} bind:value={filter} type="text" placeholder="Filter tasks (#tag for a tag)" aria-label="Filter tasks" spellcheck="false" onkeydown={onKeydown} />
    {#if filter}
      <button class="clear" title="Clear filter" aria-label="Clear filter" onclick={() => ((filter = ""), field?.focus())}>
        <CircleX size={14} />
      </button>
    {/if}
    <button
      class="option"
      class:on={includeDone}
      title="Show completed tasks"
      aria-label="Show completed tasks"
      aria-pressed={includeDone}
      onclick={() => (statusFilter = includeDone ? "open" : "all")}
    >
      <Check size={12} strokeWidth={2.5} />
    </button>
  </div>

  <div class="chips" role="group" aria-label="Filter by status">
    {#each statusChips as chip (chip.id)}
      <button class="chip" class:active={statusFilter === chip.id} onclick={() => (statusFilter = chip.id)}>
        {chip.label}
      </button>
    {/each}
  </div>

  <div class="summary-row">
    <span class="summary">{summary}</span>
    <div class="summary-actions">
      <button
        class="collapse-all"
        class:active={groupByFolder}
        title={groupByFolder ? "Grouped by folder — click to list by note" : "Group tasks by folder"}
        aria-label="Group tasks by folder"
        aria-pressed={groupByFolder}
        onclick={() => (groupByFolder = !groupByFolder)}
      >
        <Folder size={13} />
      </button>
      {#if shown.length > 1}
        <button
          class="collapse-all"
          title={allCollapsed ? "Expand all notes" : "Collapse all notes"}
          aria-label={allCollapsed ? "Expand all notes" : "Collapse all notes"}
          onclick={toggleAllCollapsed}
        >
          {#if allCollapsed}<ChevronsUpDown size={13} />{:else}<ChevronsDownUp size={13} />{/if}
        </button>
      {/if}
    </div>
  </div>

  <div class="list">
    {#if shown.length === 0 && app.vault}
      <div class="empty-tasks">
        <CheckCircle2 size={26} strokeWidth={1.6} />
        <span class="empty-title">{filter.trim() || statusFilter !== "open" ? "No matching tasks" : "All caught up"}</span>
        <span class="empty-hint">{filter.trim() || statusFilter !== "open" ? "Try clearing your filter." : "Open checklist items across your vault appear here."}</span>
      </div>
    {/if}
    {#each displayGroups as [folderLabel, groupNotes] (folderLabel)}
      {#if groupByFolder && folderLabel}
        <div class="folder-heading"><Folder size={11} /> {folderLabel}</div>
      {/if}
      {#each groupNotes as note (note.path)}
        {@const open = !collapsed.has(note.path)}
        {@const doneCount = note.total - note.open}
        {@const donePct = note.total > 0 ? Math.round((doneCount / note.total) * 100) : 0}
        <div class="note">
          <div class="note-header">
            <button class="disclosure" class:open aria-label={open ? "Collapse" : "Expand"} aria-expanded={open} onclick={() => toggleNote(note.path)}>
              <ChevronRight size={13} strokeWidth={2.25} />
            </button>
            <button class="note-title" title={note.path} onclick={() => run("open", note.path, false)}>
              <span class="title">{note.title}</span>
              {#if note.total > 0 && doneCount > 0}
                <span class="note-progress" title="{doneCount} of {note.total} done"><span class="note-progress-fill" style:width="{donePct}%"></span></span>
              {/if}
              <span class="count-chip">{note.open}{note.total !== note.open ? `/${note.total}` : ""}</span>
            </button>
          </div>
          {#if open}
            {#each note.tasks as task (task.line)}
              <div class="task" class:done={task.done} style:padding-left="{30 + Math.min(task.indent, 12) * 6}px">
                <button
                  class="box"
                  class:custom={!task.done && task.status !== " "}
                  role="checkbox"
                  aria-checked={task.done}
                  aria-label={task.done ? "Mark as not done" : "Mark as done"}
                  title={task.status !== " " && !task.done ? `Status [${task.status}] — click to complete` : task.done ? "Done — click to reopen" : "Click to complete"}
                  onclick={() => toggle(note, task.line)}
                >
                  {#if task.done}<Check size={11} strokeWidth={2.8} />{:else if task.status !== " "}{task.status}{/if}
                </button>
                <button class="text" title="Line {task.line}" onclick={() => reveal(note, task.line)}>
                  <span>{task.label}</span>
                  {#if task.due}
                    <span class="due-pill" class:overdue={!task.done && task.dueKind === "overdue"} class:today={!task.done && task.dueKind === "today"}>
                      <Calendar size={10} /> {task.dueKind === "today" ? "Today" : task.due}
                    </span>
                  {/if}
                </button>
              </div>
            {/each}
          {/if}
        </div>
      {/each}
    {/each}
  </div>
</div>

<style>
  .tasks-panel {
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
  }
  .field:focus-within {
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
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-2);
    transition: background-color 0.1s, color 0.1s;
  }
  .option:hover:not(.on) {
    background: color-mix(in srgb, var(--ui-strong-border) 55%, transparent);
    color: var(--ui-text);
  }
  .option.on {
    background: var(--ui-fill);
    color: #fff;
  }
  .chips {
    display: flex;
    gap: 4px;
    padding: 0 10px 6px;
    flex-wrap: wrap;
  }
  .chip {
    height: 21px;
    padding: 0 8px;
    border: 1px solid var(--ui-border);
    border-radius: 10px;
    background: transparent;
    color: var(--ui-text-3);
    font-size: 11px;
    font-weight: 500;
    transition: background-color 0.1s, color 0.1s, border-color 0.1s;
  }
  .chip:hover:not(.active) {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .chip.active {
    background: rgba(var(--ui-accent-rgb), 0.16);
    border-color: rgba(var(--ui-accent-rgb), 0.35);
    color: var(--ui-accent-text);
  }
  .summary-row {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 10px 6px 14px;
  }
  .summary {
    font-size: 11.5px;
    color: var(--ui-text-3);
  }
  .collapse-all {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-3);
  }
  .collapse-all:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .empty-tasks {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 36px 20px;
    text-align: center;
    color: var(--ui-text-3);
  }
  .empty-title {
    font-size: 13px;
    font-weight: 600;
    color: var(--ui-text-2);
  }
  .empty-hint {
    font-size: 12px;
    line-height: 1.45;
  }
  .note-progress {
    flex: none;
    width: 24px;
    height: 4px;
    border-radius: 2px;
    background: var(--ui-chip);
    overflow: hidden;
  }
  .note-progress-fill {
    display: block;
    height: 100%;
    border-radius: 2px;
    background: var(--ui-synced);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 8px;
  }
  .note + .note {
    margin-top: 4px;
  }
  .note-header {
    display: flex;
    align-items: center;
    height: 26px;
    margin: 0 6px;
    border-radius: 6px;
  }
  .note-header:hover {
    background: color-mix(in srgb, var(--ui-chip) 75%, transparent);
  }
  .disclosure {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 100%;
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
  .note-title {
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
    padding: 0 6px;
    border-radius: 9px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .task {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin: 0 6px;
    padding: 3px 8px 3px 30px;
    border-radius: 6px;
  }
  .task:hover {
    background: color-mix(in srgb, var(--ui-chip) 75%, transparent);
  }
  .box {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    margin-top: 1px;
    padding: 0;
    border: 1px solid var(--ui-strong-border);
    border-radius: 4px;
    background: var(--ui-editor);
    color: var(--ui-text-2);
    font-size: 10px;
    font-weight: 700;
    line-height: 1;
  }
  .box:hover {
    border-color: var(--ui-accent);
  }
  .box.custom {
    color: var(--ui-warning);
  }
  .done .box {
    background: var(--ui-fill);
    border-color: transparent;
    color: #fff;
  }
  .text {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ui-text);
    font-size: 12.5px;
    line-height: 1.45;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .done .text {
    color: var(--ui-text-3);
    text-decoration: line-through;
  }
  .summary-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .collapse-all.active {
    color: var(--ui-accent);
  }
  .folder-heading {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 8px 12px 2px;
    font-size: 11px;
    font-weight: 600;
    color: var(--ui-text-3);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .due-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-left: 6px;
    padding: 0 5px;
    border-radius: 4px;
    font-size: 10.5px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
    vertical-align: middle;
  }
  .due-pill.today {
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-accent);
    font-weight: 600;
  }
  .due-pill.overdue {
    background: rgba(235, 87, 87, 0.16);
    color: #ef6b6b;
    font-weight: 600;
  }
</style>
