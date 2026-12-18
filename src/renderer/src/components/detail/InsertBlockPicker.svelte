<!-- Rich "+ Insert" block menu mirroring slash commands for mouse-first editing. -->
<script lang="ts">
  import {
    Calendar,
    Database,
    FileCode,
    GitBranch,
    Image,
    ListTree,
    Paperclip,
    Search,
    Sigma,
    SquareChevronRight,
    Superscript,
  } from "@lucide/svelte";
  import type { Component } from "svelte";

  let {
    onblock,
    ontemplate,
    onattach,
  }: {
    onblock: (kind: string) => void;
    ontemplate: () => void;
    onattach?: () => void;
  } = $props();

  interface BlockItem {
    kind: string;
    label: string;
    detail: string;
    icon: Component<{ size?: number; strokeWidth?: number }>;
  }

  const richBlocks: BlockItem[] = [
    { kind: "math", label: "Math block", detail: "$$", icon: Sigma },
    { kind: "mermaid", label: "Mermaid diagram", detail: "```mermaid", icon: GitBranch },
    { kind: "details", label: "Collapsible section", detail: "<details>", icon: SquareChevronRight },
    { kind: "query", label: "Query block", detail: "```query", icon: Search },
    { kind: "base", label: "Base view", detail: "```base", icon: Database },
  ];

  const noteElements: BlockItem[] = [
    { kind: "footnote", label: "Footnote", detail: "[^1]", icon: Superscript },
    { kind: "toc", label: "Table of contents", detail: "[TOC]", icon: ListTree },
    { kind: "date", label: "Today’s date", detail: "YYYY-MM-DD", icon: Calendar },
    { kind: "cover", label: "Note cover & icon", detail: "banner / icon", icon: Image },
  ];
</script>

<div class="insert-picker" role="menu" aria-label="Insert block">
  <div class="group-label">Rich Blocks</div>
  {#each richBlocks as item, idx (item.kind)}
    <button
      type="button"
      class="row"
      role="menuitem"
      data-autofocus={idx === 0 ? "" : undefined}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => onblock(item.kind)}
    >
      <span class="ico"><item.icon size={14} strokeWidth={1.9} /></span>
      <span class="label">{item.label}</span>
      <span class="detail">{item.detail}</span>
    </button>
  {/each}

  <div class="sep"></div>
  <div class="group-label">Note Elements</div>
  {#each noteElements as item (item.kind)}
    <button
      type="button"
      class="row"
      role="menuitem"
      onmousedown={(e) => e.preventDefault()}
      onclick={() => onblock(item.kind)}
    >
      <span class="ico"><item.icon size={14} strokeWidth={1.9} /></span>
      <span class="label">{item.label}</span>
      <span class="detail">{item.detail}</span>
    </button>
  {/each}
  {#if onattach}
    <button
      type="button"
      class="row"
      role="menuitem"
      onmousedown={(e) => e.preventDefault()}
      onclick={onattach}
    >
      <span class="ico"><Paperclip size={14} strokeWidth={1.9} /></span>
      <span class="label">Attach file…</span>
      <span class="detail">image, PDF, media</span>
    </button>
  {/if}
  <button
    type="button"
    class="row"
    role="menuitem"
    onmousedown={(e) => e.preventDefault()}
    onclick={ontemplate}
  >
    <span class="ico"><FileCode size={14} strokeWidth={1.9} /></span>
    <span class="label">Insert template…</span>
    <span class="detail">Ctrl+Alt+T</span>
  </button>
</div>

<style>
  .insert-picker {
    display: flex;
    flex-direction: column;
    min-width: 244px;
    padding: 6px;
    gap: 1px;
  }
  .group-label {
    padding: 4px 8px 3px;
    color: var(--ui-text-3);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .sep {
    height: 1px;
    margin: 5px 6px;
    background: var(--ui-border);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text);
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.08s ease;
  }
  .row:hover,
  .row:focus-visible {
    background: var(--ui-chip);
    outline: none;
  }
  .ico {
    display: inline-flex;
    align-items: center;
    color: var(--ui-text-2);
    flex: none;
  }
  .label {
    flex: 1;
  }
  .detail {
    color: var(--ui-text-3);
    font-family: var(--hc-mono-font, ui-monospace, monospace);
    font-size: 11px;
  }
</style>
