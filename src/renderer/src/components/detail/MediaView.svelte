<!-- Native in-app PDF & Image attachment viewer with local extracted/OCR text drawer. -->
<script lang="ts">
  import { Check, Copy, ExternalLink, FileText, FolderOpen, Image, RefreshCw, ScanText, ZoomIn, ZoomOut } from "@lucide/svelte";
  import type { MediaTabView } from "@shared/ipc";
  import { call, host, run } from "../../lib/host";

  let { media }: { media: MediaTabView } = $props();

  let zoom = $state(100);
  let showText = $state(false);
  let loadingText = $state(false);
  let extractedText = $state<string | null>(null);
  let copied = $state(false);
  let reqSeq = 0;

  const assetSrc = $derived(host.assetUrl("embed", "/" + media.path, "") + `&v=${media.revision}`);

  // Reset per-file viewer state when switching media tabs.
  $effect(() => {
    void media.path;
    zoom = 100;
    extractedText = null;
    loadingText = false;
    if (showText) void loadExtractedText();
  });

  async function loadExtractedText() {
    const seq = ++reqSeq;
    loadingText = true;
    try {
      const txt = await call<string | null>("getAttachmentText", media.path);
      if (seq === reqSeq) extractedText = txt ?? "";
    } catch {
      if (seq === reqSeq) extractedText = "";
    } finally {
      if (seq === reqSeq) loadingText = false;
    }
  }

  function toggleTextDrawer() {
    showText = !showText;
    if (showText && extractedText === null) void loadExtractedText();
  }

  async function copyExtractedText() {
    if (extractedText === null) {
      await loadExtractedText();
    }
    const text = extractedText?.trim();
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1600);
    } catch {}
  }
</script>

<div class="media-view">
  <div class="media-toolbar">
    <span class="kind-badge" class:pdf={media.kind === "pdf"}>
      {#if media.kind === "pdf"}<FileText size={12} /> PDF{:else}<Image size={12} /> IMAGE{/if}
    </span>
    <span class="media-path" title={media.path}>{media.path}</span>

    <div class="media-actions">
      {#if media.kind === "image"}
        <button class="tool-btn" title="Zoom out" onclick={() => (zoom = Math.max(25, zoom - 25))}>
          <ZoomOut size={14} />
        </button>
        <button class="tool-btn zoom-label" title="Reset zoom" onclick={() => (zoom = 100)}>
          {zoom}%
        </button>
        <button class="tool-btn" title="Zoom in" onclick={() => (zoom = Math.min(400, zoom + 25))}>
          <ZoomIn size={14} />
        </button>
        <span class="sep"></span>
      {/if}

      <button class="tool-btn" class:active={showText} title="Show local extracted / OCR text" onclick={toggleTextDrawer}>
        <ScanText size={14} />
        <span>{media.kind === "pdf" ? "Extracted Text" : "OCR Text"}</span>
      </button>

      <button class="tool-btn" title="Copy local extracted / OCR text" onclick={() => void copyExtractedText()}>
        {#if copied}<Check size={14} /><span>Copied</span>{:else}<Copy size={14} /><span>Copy Text</span>{/if}
      </button>

      <button class="tool-btn" title="Show in Explorer" onclick={() => run("showInExplorer", media.path)}>
        <FolderOpen size={14} />
      </button>
      <button class="tool-btn" title="Open in default external app" onclick={() => run("openExternalFile", media.path)}>
        <ExternalLink size={14} />
      </button>
    </div>
  </div>

  <div class="media-body" class:with-drawer={showText}>
    <div class="media-stage">
      {#if media.kind === "pdf"}
        <iframe class="pdf-frame" title={media.title} src={assetSrc}></iframe>
      {:else}
        <div class="image-scroll">
          <img
            class="image-preview"
            src={assetSrc}
            alt={media.title}
            style:max-width={zoom === 100 ? "100%" : "none"}
            style:width={zoom === 100 ? "auto" : `${zoom}%`}
          />
        </div>
      {/if}
    </div>

    {#if showText}
      <aside class="ocr-drawer" aria-label="Extracted text">
        <div class="ocr-head">
          <span>{media.kind === "pdf" ? "PDF Text (100% Local)" : "Windows OCR Text (100% Local)"}</span>
          <button class="tool-btn small" title="Re-run extraction" onclick={() => void loadExtractedText()}>
            <RefreshCw size={12} />
          </button>
        </div>
        {#if loadingText}
          <p class="ocr-empty">Extracting text locally…</p>
        {:else if extractedText && extractedText.trim().length > 0}
          <pre class="ocr-content">{extractedText}</pre>
        {:else}
          <p class="ocr-empty">No selectable or recognizable text found in this file.</p>
        {/if}
      </aside>
    {/if}
  </div>
</div>

<style>
  .media-view {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--ui-editor);
  }
  .media-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 12px;
    border-bottom: 1px solid var(--ui-border);
    background: var(--ui-panel);
    font-size: 12px;
    flex: none;
  }
  .kind-badge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 7px;
    border-radius: 5px;
    font-size: 10.5px;
    font-weight: 600;
    background: rgba(var(--ui-accent-rgb), 0.14);
    color: var(--ui-accent);
    flex: none;
  }
  .kind-badge.pdf {
    background: rgba(235, 87, 87, 0.14);
    color: #ef6b6b;
  }
  .media-path {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ui-text-3);
  }
  .media-actions {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .sep {
    width: 1px;
    height: 16px;
    background: var(--ui-border);
    margin: 0 2px;
  }
  .tool-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text-2);
    font: inherit;
    font-size: 11.5px;
    cursor: default;
  }
  .tool-btn:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .tool-btn.active {
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-accent);
    border-color: rgba(var(--ui-accent-rgb), 0.35);
  }
  .tool-btn.small {
    height: 22px;
    padding: 0 5px;
  }
  .zoom-label {
    min-width: 44px;
    justify-content: center;
    font-variant-numeric: tabular-nums;
  }
  .media-body {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }
  .media-stage {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  .pdf-frame {
    flex: 1;
    width: 100%;
    height: 100%;
    border: 0;
    background: #1a1d23;
  }
  .image-scroll {
    flex: 1;
    overflow: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: var(--ui-editor);
  }
  .image-preview {
    max-height: 100%;
    object-fit: contain;
    border-radius: 6px;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.28);
  }
  .ocr-drawer {
    width: 320px;
    flex: none;
    border-left: 1px solid var(--ui-border);
    background: var(--ui-panel);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .ocr-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 10px;
    border-bottom: 1px solid var(--ui-border);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--ui-text-2);
  }
  .ocr-content {
    flex: 1;
    margin: 0;
    padding: 12px;
    overflow: auto;
    white-space: pre-wrap;
    word-break: break-word;
    font-family: var(--hc-mono, ui-monospace, monospace);
    font-size: 12px;
    line-height: 1.55;
    color: var(--ui-text);
    user-select: text;
  }
  .ocr-empty {
    margin: 16px 12px;
    font-size: 12px;
    color: var(--ui-text-3);
  }
</style>
