<!-- The right-hand panel (UI-16..UI-19): the open note's outline, its links and file info. -->
<script lang="ts">
  import { FolderOpen, GripVertical, Link2, CornerDownRight, PanelRightClose, Search, CircleX, File, Paperclip, Pencil, Sparkles, TriangleAlert, ExternalLink } from "@lucide/svelte";
  import type { RelatedNote } from "@shared/ipc";
  import type { InspectorTab } from "@shared/settings";
  import { dirname } from "@core/paths";
  import { plainText } from "@core/noteParser";
  import { app } from "../../lib/app.svelte";
  import { call, editorFor, run } from "../../lib/host";
  import { noteDetails } from "../../lib/noteDetails.svelte";
  import Segmented from "../overlays/Segmented.svelte";
  import LinkCards from "./LinkCards.svelte";
  import LocalMiniGraph from "./LocalMiniGraph.svelte";

  const tabs: { value: InspectorTab; label: string }[] = [
    { value: "outline", label: "Outline" },
    { value: "links", label: "Links" },
    { value: "info", label: "Info" },
  ];

  const tab = $derived(app.settings.inspectorTab);
  const path = $derived(app.doc?.path ?? null);

  const details = noteDetails(() => path);
  const shown = $derived(details.current);
  const headings = $derived(shown?.headings ?? []);
  const minLevel = $derived(headings.length ? Math.min(...headings.map((h) => h.level)) : 1);

  // ---------- Dragging headings to move their sections (UI-43) ----------

  /** The heading being dragged, and the list position it would land before (headings.length: the end). */
  let dragFrom = $state<number | null>(null);
  let dropBefore = $state<number | null>(null);

  /** Index just past heading `index`'s section (its subheadings move with it). */
  function sectionEnd(index: number): number {
    const level = headings[index]!.level;
    let end = index + 1;
    while (end < headings.length && headings[end]!.level > level) end++;
    return end;
  }

  const canDrop = (from: number, before: number) => before < from || before > sectionEnd(from);

  function onDragOver(event: DragEvent, index: number) {
    if (dragFrom === null) return;
    const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
    const before = event.clientY < box.top + box.height / 2 ? index : index + 1;
    if (!canDrop(dragFrom, before)) {
      dropBefore = null;
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
    dropBefore = before;
  }

  function onDrop(event: DragEvent) {
    event.preventDefault();
    if (dragFrom !== null && dropBefore !== null && canDrop(dragFrom, dropBefore)) {
      const target = dropBefore < headings.length ? headings[dropBefore]!.line : null;
      editorFor("main")?.moveSection(headings[dragFrom]!.line, target);
    }
    endDrag();
  }

  function endDrag() {
    dragFrom = null;
    dropBefore = null;
  }
  const currentHeading = $derived.by(() => {
    let found = -1;
    headings.forEach((heading, index) => {
      if (heading.line <= app.cursor.line) found = index;
    });
    return found;
  });

  const properties = $derived((shown?.properties ?? []).filter((p) => !["tags", "tag", "aliases", "alias"].includes(p.key.toLowerCase())));
  const attachments = $derived(shown?.attachments ?? []);
  const formatSize = (bytes: number) =>
    bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(bytes < 10 * 1024 ? 1 : 0)} KB` : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  const thumbUrl = (vaultPath: string) => `holocron-asset://embed/${encodeURIComponent("/" + vaultPath)}`;

  const numberFormat = new Intl.NumberFormat();
  const dateFormat = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });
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
  function countCodePoints(text: string): number {
    let count = 0;
    for (let i = 0; i < text.length; i++) {
      const code = text.charCodeAt(i);
      if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
        const next = text.charCodeAt(i + 1);
        if (next >= 0xdc00 && next <= 0xdfff) i++;
      }
      count++;
    }
    return count;
  }
  let outlineFilter = $state("");
  const filteredHeadings = $derived.by(() => {
    const q = outlineFilter.trim().toLowerCase();
    const list = headings.map((heading, index) => ({ heading, index, label: plainText(heading.text) }));
    return q ? list.filter((item) => item.label.toLowerCase().includes(q)) : list;
  });

  let words = $state(0);
  let characters = $state(0);
  $effect(() => {
    if (tab !== "info") return;
    const text = app.text;
    const timer = setTimeout(() => {
      words = countWords(text);
      characters = countCodePoints(text);
    }, 150);
    return () => clearTimeout(timer);
  });
  const folder = $derived(path ? dirname(path) : "");

  // 100% local Rust BM25/tag/graph Related Notes for the Links tab.
  let relatedNotes = $state<RelatedNote[]>([]);
  let relatedSeq = 0;
  $effect(() => {
    const curPath = path;
    const rev = app.vault?.indexRevision ?? 0;
    if (tab !== "links" || !curPath) {
      relatedNotes = [];
      return;
    }
    void rev;
    const seq = ++relatedSeq;
    void call<RelatedNote[] | undefined>("relatedNotes", curPath, 6)
      .then((res) => {
        if (seq === relatedSeq) relatedNotes = res ?? [];
      })
      .catch(() => {
        if (seq === relatedSeq) relatedNotes = [];
      });
  });

  function onOutlineKeydown(event: KeyboardEvent, pos: number) {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const next = Math.max(0, Math.min(filteredHeadings.length - 1, pos + (event.key === "ArrowDown" ? 1 : -1)));
    const targetIndex = filteredHeadings[next]?.index;
    if (targetIndex !== undefined) scroller?.querySelector<HTMLElement>(`[data-index="${targetIndex}"]`)?.focus();
  }

  let scroller = $state<HTMLElement>();
  $effect(() => {
    // Keep the current heading in view as the cursor moves (without scrolling the window).
    const index = currentHeading;
    if (index < 0 || !scroller || tab !== "outline") return;
    const row = scroller.querySelector<HTMLElement>(`[data-index="${index}"]`);
    if (!row) return;
    const box = scroller.getBoundingClientRect();
    const rect = row.getBoundingClientRect();
    if (rect.top < box.top) scroller.scrollTop -= box.top - rect.top + 8;
    else if (rect.bottom > box.bottom) scroller.scrollTop += rect.bottom - box.bottom + 8;
  });
</script>

{#snippet sectionHeader(title: string, count: number)}
  <div class="section-header">
    <span class="section-label">{title}</span>
    <span class="count-chip">{numberFormat.format(count)}</span>
  </div>
{/snippet}

{#snippet infoRow(label: string, value: string)}
  <div class="info-row">
    <span class="info-label" title={label}>{label}</span>
    <span class="info-value">{value}</span>
  </div>
{/snippet}

<div class="inspector">
  <div class="tabs">
    <Segmented label="Inspector" options={tabs} value={tab} onchange={(value) => app.setSetting("inspectorTab", value)} />
    <button class="icon-button collapse-inspector" title="Hide inspector (Ctrl+Alt+I)" aria-label="Hide inspector" onclick={() => app.setSetting("showInspector", false)}><PanelRightClose size={16} /></button>
  </div>

  {#if !path}
    <div class="no-note">No note open</div>
  {:else}
    {#key tab}
      <div class="content pane-enter" bind:this={scroller}>
        {#if tab === "outline"}
          {#if shown && headings.length === 0}
            <p class="empty">Headings in this note appear here.</p>
          {:else}
            {#if headings.length >= 6}
              <div class="outline-filter">
                <Search size={12} />
                <input type="text" bind:value={outlineFilter} placeholder="Filter headings…" aria-label="Filter headings" spellcheck="false" />
                {#if outlineFilter}
                  <button class="filter-clear" aria-label="Clear filter" onclick={() => (outlineFilter = "")}><CircleX size={12} /></button>
                {/if}
              </div>
            {/if}
            {#if filteredHeadings.length === 0}
              <p class="empty">No matching headings.</p>
            {:else}
              <ul class="outline">
                {#each filteredHeadings as { heading, index, label }, pos (index)}
                  <li
                    class:dragging={dragFrom !== null && index >= dragFrom && index < sectionEnd(dragFrom)}
                    class:drop-before={dropBefore === index}
                    class:drop-after={dropBefore === headings.length && index === headings.length - 1}
                    ondragover={(event) => onDragOver(event, index)}
                    ondrop={onDrop}
                  >
                    <button
                      draggable={!app.readingView && !outlineFilter.trim()}
                      ondragstart={(event) => {
                        dragFrom = index;
                        if (event.dataTransfer) {
                          event.dataTransfer.effectAllowed = "move";
                          event.dataTransfer.setData("text/plain", label);
                        }
                      }}
                      ondragend={endDrag}
                      class="heading"
                      class:top-level={heading.level === minLevel}
                      class:current={index === currentHeading}
                      style:padding-left="{(heading.level - minLevel) * 12 + 8}px"
                      data-index={index}
                      title={label}
                      onclick={() => run("scrollToLine", heading.line)}
                      onkeydown={(event) => onOutlineKeydown(event, pos)}
                    >
                      <span class="heading-label">{label}</span>
                      {#if !app.readingView && !outlineFilter.trim()}
                        <span class="drag-grip" aria-hidden="true"><GripVertical size={12} /></span>
                      {/if}
                    </button>
                  </li>
                {/each}
              </ul>
            {/if}
          {/if}
        {:else if tab === "links"}
          {#if shown}
            <LocalMiniGraph {path} details={shown} />
            <LinkCards {path} details={shown} />

            {#if shown.outgoing.length > 0}
              <section>
                {@render sectionHeader("Links from this note", shown.outgoing.length)}
                <div class="rows">
                  {#each shown.outgoing as link (link.target)}
                    <button
                      class="link-row outgoing"
                      class:dimmed={!link.resolved}
                      title={link.resolved ?? `Create “${link.target}”`}
                      onclick={() => run("openLink", link.target, false)}
                    >
                      <span class="link-title">
                        {#if link.resolved}<Link2 size={13} />{:else}<CornerDownRight size={13} />{/if}
                        <span class="ellipsis">{link.target}</span>
                      </span>
                      {#if !link.resolved}<span class="link-detail indent">Not created yet</span>{/if}
                    </button>
                  {/each}
                </div>
              </section>
            {/if}

            {#if relatedNotes.length > 0}
              <section>
                {@render sectionHeader("Related notes", relatedNotes.length)}
                <div class="rows">
                  {#each relatedNotes as rel (rel.path)}
                    <button
                      class="link-row outgoing related-row"
                      title="{rel.path} — click to open (Ctrl+Click for new tab)"
                      onclick={(e) => run("open", rel.path, e.ctrlKey || e.metaKey)}
                    >
                      <span class="link-title">
                        <Sparkles size={13} />
                        <span class="ellipsis">{rel.title}</span>
                      </span>
                      {#if rel.sharedTags.length > 0 || rel.sharedLinks > 0}
                        <span class="related-meta indent">
                          {#each rel.sharedTags.slice(0, 3) as t (t)}
                            <span class="rel-tag">#{t}</span>
                          {/each}
                          {#if rel.sharedLinks > 0}
                            <span class="rel-links">{rel.sharedLinks} shared {rel.sharedLinks === 1 ? "link" : "links"}</span>
                          {/if}
                        </span>
                      {/if}
                    </button>
                  {/each}
                </div>
              </section>
            {/if}
          {/if}
        {:else}
          <section class="info">
            {@render infoRow("Location", folder || "Vault root")}
            {@render infoRow("Words", numberFormat.format(words))}
            {@render infoRow("Characters", numberFormat.format(characters))}
            {#if app.doc?.created}{@render infoRow("Created", dateFormat.format(app.doc.created))}{/if}
            {#if app.doc?.modified}{@render infoRow("Modified", dateFormat.format(app.doc.modified))}{/if}
            {#if shown && shown.aliases.length > 0}{@render infoRow("Aliases", shown.aliases.join(", "))}{/if}
          </section>

          {#if properties.length > 0}
            <section>
              {@render sectionHeader("Properties", properties.length)}
              <div class="info">
                {#each properties as property, index (index)}
                  <div class="info-row prop-row">
                    <span class="info-label" title={property.key}>{property.key}</span>
                    <span class="info-value prop-values">
                      {#if property.values.length > 1}
                        {#each property.values as val, vi (vi)}
                          <span class="prop-chip">{plainText(val)}</span>
                        {/each}
                      {:else if property.values.length === 1}
                        {plainText(property.values[0]!)}
                      {:else}
                        —
                      {/if}
                    </span>
                  </div>
                {/each}
              </div>
            </section>
          {/if}

          {#if shown && shown.tags.length > 0}
            <section>
              {@render sectionHeader("Tags", shown.tags.length)}
              <div class="tags">
                {#each shown.tags as tag (tag)}
                  <button class="tag-pill" title="Notes tagged #{tag}" onclick={() => app.showQuickOpen("#" + tag)}>#{tag}</button>
                {/each}
              </div>
            </section>
          {/if}

          <section>
            <div class="section-header">
              <span class="section-label">Attachments</span>
              <span class="count-chip">{numberFormat.format(attachments.length)}</span>
              {#if !app.readingView}
                <button class="attach-add" title="Attach file…" aria-label="Attach file" onclick={() => void app.attachFiles()}>
                  <Paperclip size={11} />
                  Add…
                </button>
              {/if}
            </div>
            {#if attachments.length === 0}
              <p class="empty compact">No attachments linked in this note.</p>
            {:else}
              <ul class="attachments-list">
                {#each attachments as item (item.path ?? item.target)}
                  <li class="att-row" class:missing={item.missing}>
                    <div class="att-thumb">
                      {#if item.path && item.isImage}
                        <img src={thumbUrl(item.path)} alt="" loading="lazy" />
                      {:else if item.missing}
                        <TriangleAlert size={13} />
                      {:else}
                        <File size={13} />
                      {/if}
                    </div>
                    <div class="att-meta">
                      <span class="att-name" title={item.path ?? item.target}>{item.target}</span>
                      <span class="att-sub">
                        {#if item.missing}
                          Missing file
                        {:else}
                          {formatSize(item.size)}
                        {/if}
                      </span>
                    </div>
                    {#if item.path}
                      <div class="att-actions">
                        <button class="att-btn" title="Open in default app" aria-label="Open {item.target}" onclick={() => run("openAttachment", item.path)}>
                          <ExternalLink size={12} />
                        </button>
                        <button class="att-btn" title="Rename attachment…" aria-label="Rename {item.target}" onclick={() => (app.renamingAttachment = item.path)}>
                          <Pencil size={12} />
                        </button>
                        <button class="att-btn" title="Show in File Explorer" aria-label="Show {item.target} in File Explorer" onclick={() => run("showInFolder", item.path)}>
                          <FolderOpen size={12} />
                        </button>
                      </div>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
          </section>

          <div>
            <button class="button show-in-folder" onclick={() => path && run("showInFolder", path)}>
              <FolderOpen size={14} />
              Show in File Explorer
            </button>
          </div>
        {/if}
      </div>
    {/key}
  {/if}
</div>

<style>
  .tabs { display: flex; align-items: center; gap: 6px; }
  .tabs :global(.segmented) { flex: 1; min-width: 0; }
  .collapse-inspector { flex: none; width: 28px; height: 28px; }
  .inspector {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  .tabs {
    flex: none;
    padding: 10px 14px;
  }
  .no-note {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--ui-text-3);
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 2px 14px 20px;
    display: flex;
    flex-direction: column;
    gap: 18px;
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-top: 4px;
  }
  .empty {
    margin: 0;
    padding: 0 8px;
    font-size: 12px;
    color: var(--ui-text-3);
  }

  /* Outline */
  .outline-filter {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 6px 0 8px;
    border-radius: 6px;
    background: var(--ui-chip);
    color: var(--ui-text-3);
  }
  .outline-filter input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
    color: var(--ui-text);
    font-size: 12px;
    outline: none;
  }
  .outline-filter input::placeholder {
    color: var(--ui-text-3);
  }
  .filter-clear {
    display: inline-flex;
    padding: 2px;
    border: 0;
    background: transparent;
    color: var(--ui-text-3);
  }
  .filter-clear:hover {
    color: var(--ui-text);
  }
  .heading {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .heading-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .drag-grip {
    flex: none;
    display: inline-flex;
    color: var(--ui-faint);
    opacity: 0;
    cursor: grab;
    transition: opacity 0.1s;
  }
  .heading:hover .drag-grip {
    opacity: 0.85;
  }
  .prop-values {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 4px;
  }
  .prop-chip {
    padding: 0 6px;
    border-radius: 9px;
    background: var(--ui-chip);
    color: var(--ui-text);
    font-size: 11px;
  }
  /* Dragging a heading: its section dims, a line shows where it will land. */
  .outline li {
    position: relative;
  }
  .outline li.dragging {
    opacity: 0.4;
  }
  .outline li.drop-before::before,
  .outline li.drop-after::after {
    content: "";
    position: absolute;
    left: 6px;
    right: 6px;
    height: 2px;
    border-radius: 1px;
    background: var(--ui-accent);
    pointer-events: none;
  }
  .outline li.drop-before::before {
    top: -1px;
  }
  .outline li.drop-after::after {
    bottom: -1px;
  }
  .outline {
    list-style: none;
    margin: 0 -6px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .heading {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    width: 100%;
    padding: 4px 8px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-2);
    font-size: 13px;
    line-height: 1.35;
    text-align: left;
    overflow-wrap: anywhere;
    transition: background 0.1s;
  }
  .heading.top-level {
    color: var(--ui-body);
    font-weight: 500;
  }
  .heading:hover {
    background: var(--ui-chip);
  }
  .heading.current {
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent-text);
  }

  /* Links (backlinks and mentions: LinkCards.svelte) */
  .rows {
    display: flex;
    flex-direction: column;
    margin: 0 -6px;
  }
  .link-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    padding: 4px 8px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    text-align: left;
  }
  .link-row:hover {
    background: var(--ui-chip);
  }
  .link-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 13px;
    color: var(--ui-accent-text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .link-title :global(svg) {
    flex: none;
    opacity: 0.8;
  }
  .ellipsis {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .link-row.dimmed .link-title {
    color: var(--ui-text-3);
  }
  .link-detail {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 11px;
    color: var(--ui-text-3);
    overflow-wrap: anywhere;
  }
  .link-detail.indent {
    padding-left: 19px;
  }

  /* Info */
  .info {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .info-row {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: 12px;
  }
  .info-label {
    flex: none;
    width: 80px;
    color: var(--ui-text-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .info-value {
    flex: 1;
    min-width: 0;
    color: var(--ui-body);
    overflow-wrap: anywhere;
    user-select: text;
    cursor: text;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .show-in-folder {
    margin-top: 2px;
    height: 28px;
    padding: 0 12px;
    font-size: 12px;
  }
  .attach-add {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border: 0;
    background: transparent;
    color: var(--ui-accent-text);
    font-size: 11px;
    padding: 2px 5px;
    border-radius: 5px;
    cursor: pointer;
  }
  .attach-add:hover {
    background: var(--ui-chip);
  }
  .empty.compact {
    padding: 2px 0;
    text-align: left;
    font-size: 11.5px;
  }
  .attachments-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .att-row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border-radius: 6px;
    background: var(--ui-chip);
  }
  .att-row.missing {
    background: color-mix(in srgb, var(--ui-warning) 10%, transparent);
  }
  .att-thumb {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: 4px;
    overflow: hidden;
    background: var(--ui-panel);
    color: var(--ui-text-3);
  }
  .att-row.missing .att-thumb {
    color: var(--ui-warning);
  }
  .att-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .att-meta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .att-name {
    font-size: 12px;
    color: var(--ui-text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .att-sub {
    font-size: 10.5px;
    color: var(--ui-text-3);
    font-variant-numeric: tabular-nums;
  }
  .att-row.missing .att-sub {
    color: var(--ui-warning);
  }
  .att-actions {
    flex: none;
    display: flex;
    align-items: center;
    gap: 1px;
    opacity: 0.72;
  }
  .att-row:hover .att-actions,
  .att-row:focus-within .att-actions {
    opacity: 1;
  }
  .att-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--ui-text-2);
    cursor: pointer;
  }
  .att-btn:hover {
    background: var(--ui-panel);
    color: var(--ui-text);
  }
  .related-row .link-title :global(svg) {
    color: var(--ui-accent);
  }
  .related-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    margin-top: 2px;
    font-size: 10.5px;
    color: var(--ui-text-3);
  }
  .rel-tag {
    padding: 0 5px;
    border-radius: 4px;
    background: rgba(var(--ui-accent-rgb), 0.12);
    color: var(--ui-accent);
  }
  .rel-links {
    color: var(--ui-text-3);
  }
</style>
