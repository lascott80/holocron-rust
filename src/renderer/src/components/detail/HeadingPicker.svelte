<!-- Typography-scaled Heading / Paragraph picker for the formatting bar. -->
<script lang="ts">
  import { Check } from "@lucide/svelte";
  import { commandById } from "../../lib/commands";

  let {
    activeLevel,
    onpick,
  }: {
    activeLevel: number;
    onpick: (level: number) => void;
  } = $props();

  const items = [
    { level: 1, id: "heading1", label: "Heading 1", prefix: "#", size: 18, weight: 700 },
    { level: 2, id: "heading2", label: "Heading 2", prefix: "##", size: 16, weight: 700 },
    { level: 3, id: "heading3", label: "Heading 3", prefix: "###", size: 14.5, weight: 650 },
    { level: 4, id: "heading4", label: "Heading 4", prefix: "####", size: 13.5, weight: 600 },
    { level: 5, id: "heading5", label: "Heading 5", prefix: "#####", size: 12.5, weight: 600 },
    { level: 6, id: "heading6", label: "Heading 6", prefix: "######", size: 12, weight: 600 },
    { level: 0, id: "heading0", label: "Paragraph", prefix: "¶", size: 13, weight: 400 },
  ];
</script>

<div class="heading-picker" role="menu" aria-label="Text style">
  {#each items as item, idx (item.id)}
    {#if item.level === 0}
      <div class="sep"></div>
    {/if}
    {@const active = activeLevel === item.level}
    {@const shortcut = commandById.get(item.id)?.shortcut}
    <button
      type="button"
      class="row"
      class:active
      role="menuitemradio"
      aria-checked={active}
      data-autofocus={idx === 0 ? "" : undefined}
      onmousedown={(e) => e.preventDefault()}
      onclick={() => onpick(item.level)}
    >
      <span class="check">{#if active}<Check size={13} strokeWidth={2.4} />{/if}</span>
      <span class="prefix">{item.prefix}</span>
      <span class="label" style:font-size="{item.size}px" style:font-weight={item.weight}>{item.label}</span>
      {#if shortcut}
        <span class="shortcut">{shortcut}</span>
      {/if}
    </button>
  {/each}
</div>

<style>
  .heading-picker {
    display: flex;
    flex-direction: column;
    min-width: 240px;
    padding: 5px;
    gap: 1px;
  }
  .sep {
    height: 1px;
    margin: 4px 6px;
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
    text-align: left;
    cursor: pointer;
    transition: background-color 0.08s ease;
  }
  .row:hover,
  .row:focus-visible {
    background: var(--ui-chip);
    outline: none;
  }
  .row.active {
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent);
  }
  .check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    flex: none;
    color: var(--ui-accent);
  }
  .prefix {
    width: 34px;
    flex: none;
    color: var(--ui-text-3);
    font-family: var(--hc-mono-font, ui-monospace, monospace);
    font-size: 11px;
  }
  .row.active .prefix {
    color: var(--ui-accent);
  }
  .label {
    flex: 1;
    line-height: 1.25;
  }
  .shortcut {
    flex: none;
    margin-left: 10px;
    color: var(--ui-text-3);
    font-size: 11px;
  }
</style>
