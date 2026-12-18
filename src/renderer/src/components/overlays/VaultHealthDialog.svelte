<!-- Local Vault Health Audit: broken wikilinks, orphan notes, duplicate titles, and largest attachments. -->
<script lang="ts">
  import { AlertTriangle, Copy, FileText, HardDrive, HeartPulse, Link2Off, Plus, RefreshCw, Unlink } from "@lucide/svelte";
  import type { VaultHealth } from "@shared/ipc";
  import { dirname, stem } from "@core/paths";
  import { app } from "../../lib/app.svelte";
  import { call, run } from "../../lib/host";
  import Modal from "./Modal.svelte";

  type Tab = "broken" | "orphans" | "duplicates" | "attachments";

  let tab = $state<Tab>("broken");
  let loading = $state(true);
  let health = $state<VaultHealth | null>(null);

  const formatSize = (bytes: number) =>
    bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${(bytes / 1024).toFixed(1)} KB` : `${(bytes / (1024 * 1024)).toFixed(2)} MB`;

  async function refresh() {
    loading = true;
    try {
      health = (await call<VaultHealth | null>("vaultHealth")) ?? null;
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    void app.vault?.indexRevision;
    void refresh();
  });

  function close() {
    app.vaultHealthOpen = false;
  }

  function openPath(path: string, newTab = false) {
    close();
    run("open", path, newTab);
  }

  function createMissing(target: string) {
    close();
    run("openLink", target, false);
  }
</script>

<Modal label="Vault Health" width={680} onclose={close}>
  <div class="health">
    <header class="head">
      <div class="title-wrap">
        <HeartPulse size={17} />
        <div>
          <h2>Vault Health</h2>
          {#if health}
            <p class="sub">
              {health.noteCount.toLocaleString()} notes · {health.attachmentCount.toLocaleString()} attachments · {health.indexedMediaCount.toLocaleString()} PDFs/screenshots indexed locally
            </p>
          {/if}
        </div>
      </div>
      <div class="head-actions">
        <button class="button small" title="Re-index vault PDFs & screenshots locally" onclick={() => run("reIndexMedia")}>
          Re-index Media
        </button>
        <button class="button small" title="Re-run audit" onclick={() => void refresh()}>
          <RefreshCw size={12} /> Refresh
        </button>
      </div>
    </header>

    <div class="tabs" role="tablist">
      <button class="tab" class:active={tab === "broken"} role="tab" aria-selected={tab === "broken"} onclick={() => (tab = "broken")}>
        <Link2Off size={13} /> Broken Links
        <span class="badge">{health?.brokenLinks.length ?? 0}</span>
      </button>
      <button class="tab" class:active={tab === "orphans"} role="tab" aria-selected={tab === "orphans"} onclick={() => (tab = "orphans")}>
        <Unlink size={13} /> Orphans
        <span class="badge">{health?.orphans.length ?? 0}</span>
      </button>
      <button class="tab" class:active={tab === "duplicates"} role="tab" aria-selected={tab === "duplicates"} onclick={() => (tab = "duplicates")}>
        <Copy size={13} /> Duplicate Titles
        <span class="badge">{health?.duplicateTitles.length ?? 0}</span>
      </button>
      <button class="tab" class:active={tab === "attachments"} role="tab" aria-selected={tab === "attachments"} onclick={() => (tab = "attachments")}>
        <HardDrive size={13} /> Largest Files
        <span class="badge">{health?.largestAttachments.length ?? 0}</span>
      </button>
    </div>

    <div class="body">
      {#if loading && !health}
        <p class="empty">Scanning vault…</p>
      {:else if !health}
        <p class="empty">No vault open.</p>
      {:else if tab === "broken"}
        {#if health.brokenLinks.length === 0}
          <p class="empty ok">No broken wikilinks found — every link resolves cleanly.</p>
        {:else}
          <ul class="rows">
            {#each health.brokenLinks as item (item.target)}
              <li class="row-card">
                <div class="row-top">
                  <span class="target"><AlertTriangle size={13} /> [[{item.target}]]</span>
                  <button class="button small" onclick={() => createMissing(item.target)}><Plus size={12} /> Create note</button>
                </div>
                <div class="sources">
                  Referenced in:
                  {#each item.sources as src (src)}
                    <button class="source-pill" title={src} onclick={() => openPath(src)}>{stem(src)}</button>
                  {/each}
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      {:else if tab === "orphans"}
        {#if health.orphans.length === 0}
          <p class="empty ok">No orphan notes — every note connects to the graph.</p>
        {:else}
          <ul class="rows">
            {#each health.orphans as notePath (notePath)}
              <li>
                <button class="flat-row" onclick={() => openPath(notePath)}>
                  <FileText size={13} />
                  <span class="name">{stem(notePath)}</span>
                  <span class="meta">{dirname(notePath) || "Vault root"}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {:else if tab === "duplicates"}
        {#if health.duplicateTitles.length === 0}
          <p class="empty ok">All note titles are unique across folders.</p>
        {:else}
          <ul class="rows">
            {#each health.duplicateTitles as dup (dup.title)}
              <li class="row-card">
                <div class="row-top">
                  <span class="target">{dup.title}</span>
                  <span class="meta">{dup.paths.length} copies</span>
                </div>
                <div class="sources">
                  {#each dup.paths as p (p)}
                    <button class="source-pill" onclick={() => openPath(p)}>{p}</button>
                  {/each}
                </div>
              </li>
            {/each}
          </ul>
        {/if}
      {:else}
        {#if health.largestAttachments.length === 0}
          <p class="empty">No attachments in this vault.</p>
        {:else}
          <ul class="rows">
            {#each health.largestAttachments as att (att.path)}
              <li>
                <button class="flat-row" onclick={() => openPath(att.path, true)}>
                  <span class="kind-pill">{att.kind.toUpperCase()}</span>
                  <span class="name" title={att.path}>{att.name}</span>
                  <span class="meta">{formatSize(att.size)}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>
  </div>
</Modal>

<style>
  .health {
    display: flex;
    flex-direction: column;
    max-height: 76vh;
    color: var(--ui-text);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 16px 18px 12px;
    border-bottom: 1px solid var(--ui-border);
  }
  .title-wrap {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--ui-accent);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    color: var(--ui-text);
  }
  .sub {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--ui-text-3);
  }
  .head-actions {
    display: flex;
    gap: 6px;
  }
  .tabs {
    display: flex;
    gap: 4px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--ui-border);
    background: var(--ui-panel);
  }
  .tab {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    padding: 0 10px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text-2);
    font: inherit;
    font-size: 12px;
    cursor: default;
  }
  .tab:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .tab.active {
    background: rgba(var(--ui-accent-rgb), 0.14);
    border-color: rgba(var(--ui-accent-rgb), 0.35);
    color: var(--ui-accent);
    font-weight: 500;
  }
  .badge {
    font-size: 10.5px;
    padding: 0 5px;
    border-radius: 99px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
  }
  .body {
    flex: 1;
    min-height: 240px;
    overflow: auto;
    padding: 12px 14px 16px;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .row-card {
    padding: 10px 12px;
    border: 1px solid var(--ui-border);
    border-radius: 8px;
    background: var(--ui-panel);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .target {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--ui-text);
  }
  .sources {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
    color: var(--ui-text-3);
  }
  .source-pill {
    padding: 2px 7px;
    border: 1px solid var(--ui-border);
    border-radius: 5px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
    font: inherit;
    font-size: 11px;
  }
  .source-pill:hover {
    color: var(--ui-accent);
    border-color: rgba(var(--ui-accent-rgb), 0.45);
  }
  .flat-row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: transparent;
    color: var(--ui-text);
    font: inherit;
    font-size: 12.5px;
    text-align: left;
  }
  .flat-row:hover {
    background: var(--ui-chip);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    font-size: 11.5px;
    color: var(--ui-text-3);
    flex: none;
  }
  .kind-pill {
    font-size: 10px;
    font-weight: 700;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent);
  }
  .empty {
    margin: 32px 0;
    text-align: center;
    font-size: 13px;
    color: var(--ui-text-3);
  }
  .empty.ok {
    color: var(--ui-text-2);
  }
</style>
