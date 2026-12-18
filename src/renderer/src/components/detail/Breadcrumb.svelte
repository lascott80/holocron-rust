<!-- The note's place in the vault (UI-05): the vault, its folders separated by
     "/", then the note's title (".md" is implied; other extensions show). -->
<script lang="ts">
  import { isNote, title } from "@core/paths";
  import { app } from "../../lib/app.svelte";

  // The note, or the canvas or base the active tab shows (UI-45, UI-46: their names keep the extension).
  const path = $derived(app.doc?.path ?? app.vault?.canvas?.path ?? app.vault?.base?.path ?? app.vault?.media?.path ?? "");
  const parts = $derived(path.split("/").filter(Boolean));
  const folders = $derived(parts.slice(0, -1));
  const fileName = $derived(isNote(path) ? title(path) : (parts.at(-1) ?? ""));

  function openFolderSearch(folderPath: string) {
    if (!app.settings.showSidebar) app.setSetting("showSidebar", true);
    app.sidebarMode = "search";
    const escaped = folderPath.includes(" ") ? `"${folderPath}"` : folderPath;
    app.searchText = folderPath ? `path:${escaped} ` : "";
    app.searchFocusRequest++;
  }
</script>

<nav class="breadcrumb" aria-label="Note location" title={path}>
  {#if app.vault}
    <button class="folder vault" title="Show files in {app.vault.name}" onclick={() => {
      if (!app.settings.showSidebar) app.setSetting("showSidebar", true);
      app.sidebarMode = "files";
    }}>{app.vault.name}</button>
    <span class="slash" aria-hidden="true">/</span>
  {/if}
  {#each folders as folder, index (index)}
    {@const prefix = folders.slice(0, index + 1).join("/")}
    <button class="folder" title="Search in {prefix}" onclick={() => openFolderSearch(prefix)}>{folder}</button>
    <span class="slash" aria-hidden="true">/</span>
  {/each}
  <span class="file" aria-current="page">{fileName}</span>
</nav>

<style>
  .breadcrumb {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 34px;
    flex: none;
    padding: 0 20px;
    overflow: hidden;
    color: var(--ui-text-3);
    font-size: 12px;
    white-space: nowrap;
  }
  .folder {
    flex: 0 1 auto;
    min-width: 24px;
    height: 22px;
    padding: 0 5px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transition: background-color 0.1s, color 0.1s;
  }
  .folder:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .vault {
    color: var(--ui-text-3);
  }
  .slash {
    flex: none;
    color: var(--ui-faint);
    padding: 0 1px;
  }
  .file {
    flex: 0 1 auto;
    min-width: 0;
    padding: 0 5px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--ui-text);
    font-weight: 500;
  }
</style>
