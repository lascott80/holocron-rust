<!-- Smart Link popover: quick Note Link ([[…]]) or Web Link with clipboard URL auto-detect. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { FileText, Globe } from "@lucide/svelte";

  let {
    initialLabel = "",
    onweblink,
    onwikilink,
  }: {
    initialLabel?: string;
    onweblink: (url: string, label: string) => void;
    onwikilink: () => void;
  } = $props();

  let url = $state("");
  let label = $state("");
  let clipboardHint = $state(false);

  onMount(async () => {
    label = initialLabel;
    try {
      const clip = (await navigator.clipboard.readText()).trim();
      if (/^https?:\/\/\S+$/i.test(clip) && !url) {
        url = clip;
        clipboardHint = true;
      }
    } catch {
      // Clipboard access can be denied when unfocused; ignore quietly.
    }
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    onweblink(url.trim(), label.trim());
  }
</script>

<div class="link-picker">
  <button
    type="button"
    class="quick-action"
    onmousedown={(e) => e.preventDefault()}
    onclick={onwikilink}
  >
    <FileText size={14} strokeWidth={2} />
    <span class="qa-text">
      <strong>Note link</strong>
      <small>Insert <code>[[…]]</code> and pick a note</small>
    </span>
  </button>

  <div class="divider"></div>

  <form class="form" onsubmit={submit}>
    <div class="section-title">
      <Globe size={12} strokeWidth={2} />
      <span>Web link</span>
      {#if clipboardHint}
        <span class="clip-pill">From clipboard</span>
      {/if}
    </div>
    <input
      class="field"
      type="text"
      bind:value={url}
      placeholder="https://example.com"
      aria-label="Link URL"
      data-autofocus
    />
    <input
      class="field"
      type="text"
      bind:value={label}
      placeholder="Display text (optional)"
      aria-label="Link text"
    />
    <div class="actions">
      <button type="submit" class="insert-btn">Insert link</button>
    </div>
  </form>
</div>

<style>
  .link-picker {
    width: 264px;
    padding: 8px;
  }
  .quick-action {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 9px;
    border: 1px solid var(--ui-border);
    border-radius: 7px;
    background: var(--ui-chip);
    color: var(--ui-text);
    text-align: left;
    cursor: pointer;
    transition: border-color 0.08s ease, background-color 0.08s ease;
  }
  .quick-action:hover,
  .quick-action:focus-visible {
    border-color: var(--ui-accent);
    background: rgba(var(--ui-accent-rgb), 0.1);
    outline: none;
  }
  .qa-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .qa-text strong {
    font-size: 12.5px;
    font-weight: 600;
  }
  .qa-text small {
    color: var(--ui-text-3);
    font-size: 11px;
  }
  .divider {
    height: 1px;
    margin: 9px 2px;
    background: var(--ui-border);
  }
  .form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .section-title {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--ui-text-2);
    font-size: 11px;
    font-weight: 600;
  }
  .clip-pill {
    margin-left: auto;
    padding: 1px 6px;
    border-radius: 99px;
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent);
    font-size: 10px;
    font-weight: 600;
  }
  .field {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 8px;
    border: 1px solid var(--ui-border);
    border-radius: 6px;
    background: var(--ui-field, var(--ui-chip));
    color: var(--ui-text);
    font-size: 12.5px;
    outline: none;
  }
  .field:focus {
    border-color: var(--ui-accent);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    margin-top: 2px;
  }
  .insert-btn {
    padding: 5px 12px;
    border: 0;
    border-radius: 6px;
    background: var(--ui-accent);
    color: var(--ui-accent-ink, #fff);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .insert-btn:hover {
    filter: brightness(1.06);
  }
</style>
