<!-- Rename Attachment…: renames a vault attachment in place and updates
     every link to it across all notes (with dry-run verification and Undo). -->
<script lang="ts">
  import { Paperclip } from "@lucide/svelte";
  import { basename, dirname, extname, stem } from "@core/paths";
  import { sanitizeAttachmentName } from "@core/attachments";
  import { app } from "../../lib/app.svelte";
  import { run } from "../../lib/host";
  import Modal from "./Modal.svelte";

  const from = $derived(app.renamingAttachment ?? "");
  const currentName = $derived(basename(from));
  const currentExt = $derived(extname(from));
  const folder = $derived(dirname(from));

  let name = $state(basename(app.renamingAttachment ?? ""));
  let field = $state<HTMLInputElement | null>(null);

  $effect(() => {
    if (!field) return;
    // Select just the stem so typing replaces the base name while keeping the extension.
    const baseLen = currentExt ? stem(currentName).length : currentName.length;
    field.setSelectionRange(0, baseLen);
  });

  const cleaned = $derived(sanitizeAttachmentName(name, ""));
  const finalExt = $derived(cleaned.ext || currentExt);
  const finalName = $derived(cleaned.base ? (finalExt ? `${cleaned.base}.${finalExt}` : cleaned.base) : "");
  const unchanged = $derived(finalName === currentName);
  const canRename = $derived(finalName !== "" && !unchanged);

  function close() {
    app.renamingAttachment = null;
  }

  function submit() {
    if (!canRename || !from) return;
    run("renameAttachment", from, name.trim());
    close();
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      submit();
    }
  }
</script>

<Modal width={440} labelledby="rename-attachment-title" onclose={close}>
  <div class="dialog">
    <div class="badge"><Paperclip size={18} /></div>
    <div class="text">
      <h2 id="rename-attachment-title">Rename “{currentName}”</h2>
      {#if folder}<p class="folder">{folder}</p>{/if}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="field"
        type="text"
        spellcheck="false"
        autocomplete="off"
        placeholder="Attachment name"
        aria-label="New attachment name"
        bind:this={field}
        bind:value={name}
        onkeydown={onKeydown}
        data-autofocus
      />
      <p class="hint">
        {#if finalName && finalName !== name.trim() && !unchanged}
          Will be saved as “{finalName}” and links in every note will be updated.
        {:else}
          Updates links to this file across every note; Undo Last Attachment Change puts it back.
        {/if}
      </p>
    </div>
  </div>
  <div class="actions">
    <button class="button" onclick={close}>Cancel</button>
    <button class="button primary" disabled={!canRename} onclick={submit}>Rename</button>
  </div>
</Modal>

<style>
  .dialog {
    display: flex;
    gap: 14px;
    padding: 22px 22px 18px;
  }
  .badge {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 40px;
    height: 40px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--ui-accent) 16%, transparent);
    color: var(--ui-accent);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .folder {
    margin: 0;
    font-size: 11.5px;
    color: var(--ui-text-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--ui-text-3);
    line-height: 1.4;
  }
  .field {
    width: 100%;
    height: 30px;
    padding: 0 9px;
    border: 1px solid var(--ui-border);
    border-radius: 6px;
    background: var(--ui-panel);
    color: var(--ui-text);
    font: inherit;
    font-size: 13px;
  }
  .field:focus {
    outline: none;
    border-color: var(--ui-accent);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 14px 22px;
    border-top: 1px solid var(--ui-border);
    background: var(--ui-panel);
  }
  .actions .button {
    height: 32px;
    min-width: 92px;
  }
</style>
