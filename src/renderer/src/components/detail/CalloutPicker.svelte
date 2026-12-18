<!-- Visual callout type picker with color-coded icons and collapsible toggle. -->
<script lang="ts">
  import {
    Bug,
    CircleCheck,
    CircleQuestionMark,
    Flame,
    Info,
    List,
    Pencil,
    Quote,
    TriangleAlert,
    Zap,
  } from "@lucide/svelte";
  import type { Component } from "svelte";

  let { onpick }: { onpick: (type: string, collapsible: boolean) => void } = $props();

  let collapsible = $state(false);

  interface CalloutChoice {
    type: string;
    label: string;
    tone: "blue" | "green" | "purple" | "yellow" | "red" | "gray";
    icon: Component<{ size?: number; strokeWidth?: number }>;
  }

  const choices: CalloutChoice[] = [
    { type: "note", label: "Note", tone: "blue", icon: Pencil },
    { type: "info", label: "Info", tone: "blue", icon: Info },
    { type: "tip", label: "Tip", tone: "green", icon: Flame },
    { type: "success", label: "Success", tone: "green", icon: CircleCheck },
    { type: "question", label: "Question", tone: "purple", icon: CircleQuestionMark },
    { type: "example", label: "Example", tone: "purple", icon: List },
    { type: "warning", label: "Warning", tone: "yellow", icon: TriangleAlert },
    { type: "danger", label: "Danger", tone: "red", icon: Zap },
    { type: "bug", label: "Bug", tone: "red", icon: Bug },
    { type: "quote", label: "Quote", tone: "gray", icon: Quote },
  ];
</script>

<div class="callout-picker">
  <div class="header">Insert callout</div>
  <div class="grid">
    {#each choices as item, idx (item.type)}
      <button
        type="button"
        class="item tone-{item.tone}"
        data-autofocus={idx === 0 ? "" : undefined}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => onpick(item.type, collapsible)}
      >
        <span class="badge"><item.icon size={13} strokeWidth={2.1} /></span>
        <span class="name">{item.label}</span>
      </button>
    {/each}
  </div>
  <label class="footer">
    <input type="checkbox" bind:checked={collapsible} />
    <span>Start collapsed</span>
    <code>[!type]-</code>
  </label>
</div>

<style>
  .callout-picker {
    width: 248px;
    padding: 8px;
  }
  .header {
    padding: 2px 4px 6px;
    color: var(--ui-text-3);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.03em;
    text-transform: uppercase;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 4px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text);
    font-size: 12.5px;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.08s ease, border-color 0.08s ease;
  }
  .item:hover,
  .item:focus-visible {
    background: var(--ui-chip);
    border-color: var(--ui-border);
    outline: none;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    flex: none;
  }
  .tone-blue .badge { background: rgba(59, 130, 246, 0.16); color: #60a5fa; }
  .tone-green .badge { background: rgba(34, 197, 94, 0.16); color: #4ade80; }
  .tone-purple .badge { background: rgba(168, 85, 247, 0.16); color: #c084fc; }
  .tone-yellow .badge { background: rgba(234, 179, 8, 0.16); color: #facc15; }
  .tone-red .badge { background: rgba(239, 68, 68, 0.16); color: #f87171; }
  .tone-gray .badge { background: rgba(148, 163, 184, 0.16); color: #94a3b8; }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .footer {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-top: 8px;
    padding: 7px 4px 2px;
    border-top: 1px solid var(--ui-border);
    color: var(--ui-text-2);
    font-size: 12px;
    cursor: pointer;
    user-select: none;
  }
  .footer input {
    accent-color: var(--ui-accent);
    margin: 0;
  }
  .footer code {
    margin-left: auto;
    padding: 1px 5px;
    border-radius: 4px;
    background: var(--ui-chip);
    color: var(--ui-text-3);
    font-size: 11px;
  }
</style>
