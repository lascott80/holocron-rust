<!-- Hosts the CodeMirror editor (src/editor). It's created once and never
     unmounted, then reused for every note (REQUIREMENTS ARC-03). Keeps its
     appearance, mode and focus mode in sync, and handles files dropped from
     File Explorer (linked if in the vault, else copied in — VLT-10). -->
<script lang="ts">
  import { mount, onMount, tick, unmount } from "svelte";
  import { app } from "../lib/app.svelte";
  import { call, editorFor } from "../lib/host";
  import { editorVariables } from "../lib/theme";
  import { editorHotkeys, zoomText } from "../lib/commands";
  import BacklinksPanel from "./detail/BacklinksPanel.svelte";

  let { visible }: { visible: boolean } = $props();
  let dragging = $state(false);
  let host: HTMLDivElement;

  onMount(() => {
    // The editor module looks up #editor and announces "ready" when it loads.
    void import("@editor/main.js");
    // Not passive: it has to stop Chromium's own page zoom.
    host.addEventListener("wheel", onWheel, { passive: false });
    const unlistenDrop = window.holocronHost?.onOsFileDrop?.((paths, x, y) => {
      if (!visible || mainReading || !host) return;
      const rect = host.getBoundingClientRect();
      if (x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) return;
      void call<string[]>("importFiles", paths, app.doc?.path ?? null).then((texts) => {
        if (texts?.length) editorFor("main")?.insertAtPoint(x, y, texts.join("\n") + "\n");
      });
    });
    return () => {
      host.removeEventListener("wheel", onWheel);
      unlistenDrop?.();
    };
  });

  // The main editor's own settings; other panes apply theirs in PaneEditor (UI-40).
  $effect(() => {
    const vars = editorVariables(app.state.isDark, app.settings);
    const mode = app.state.isDark ? "dark" : "light";
    if (app.editorReady) editorFor("main")?.setAppearance(vars, mode);
  });

  $effect(() => {
    const mode = app.settings.editorMode === "livePreview" ? "live" : app.settings.editorMode;
    if (app.editorReady) editorFor("main")?.setMode(mode);
  });

  $effect(() => {
    const on = app.focusMode;
    if (app.editorReady) editorFor("main")?.setFocusMode(on);
  });

  $effect(() => {
    const on = app.settings.typewriterMode;
    if (app.editorReady) editorFor("main")?.setTypewriterMode?.(on);
  });

  $effect(() => {
    const mode = app.settings.revealMarkup;
    if (app.editorReady) editorFor("main")?.setRevealMode(mode);
  });

  // If main asked to focus the editor before state made it visible (display: none), focus once shown.
  $effect(() => {
    if (visible && app.editorReady && app.pendingMainFocus) {
      app.pendingMainFocus = false;
      void tick().then(() => {
        if (visible) editorFor("main")?.focus();
      });
    }
  });

  // ```base blocks render the Base view inline (read-only), and ```query blocks follow the index (§9.5).
  $effect(() => {
    if (!app.editorReady) return;
    editorFor("main")?.setBlockHost({
      mountBase: (target, source) => {
        let destroyed = false;
        let instance: Record<string, unknown> | null = null;
        void import("./detail/BaseView.svelte").then(({ default: BaseView }) => {
          if (!destroyed) instance = mount(BaseView, { target, props: { source } });
        });
        return () => {
          destroyed = true;
          if (instance) void unmount(instance);
        };
      },
    });
  });
  $effect(() => {
    const revision = app.vault?.indexRevision;
    if (revision !== undefined && app.editorReady) editorFor("main")?.indexChanged();
  });

  // Custom shortcuts (HK-01): the editor's keymap follows Settings › Hotkeys at once.
  $effect(() => {
    const entries = editorHotkeys();
    if (app.editorReady) editorFor("main")?.setHotkeys(entries);
  });

  function hasFiles(event: DragEvent) {
    return event.dataTransfer?.types.includes("Files") ?? false;
  }

  const mainReading = $derived(app.settings.editorMode === "reading");

  function onDragOver(event: DragEvent) {
    if (!hasFiles(event) || mainReading) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
    dragging = true;
  }

  // Ctrl+scroll (or a touchpad pinch, which Chromium reports as Ctrl+wheel) zooms the text.
  let wheelZoom = 0;
  function onWheel(event: WheelEvent) {
    if (!event.ctrlKey || (event.target as Element | null)?.closest?.(".hc-diagram-viewer")) return;
    event.preventDefault();
    wheelZoom += event.deltaY;
    // A mouse notch is ~100; pinches send many small deltas.
    while (Math.abs(wheelZoom) >= 50) {
      zoomText(wheelZoom > 0 ? -1 : 1);
      wheelZoom -= Math.sign(wheelZoom) * 50;
    }
  }

  async function onDrop(event: DragEvent) {
    dragging = false;
    if (!hasFiles(event) || mainReading) return;
    // Handle file drops ourselves: CodeMirror would insert file contents.
    event.preventDefault();
    event.stopPropagation();
    const files = [...(event.dataTransfer?.files ?? [])].map((file) => window.holocronHost.pathForFile(file)).filter(Boolean);
    if (!files.length) return;
    const texts = await call<string[]>("importFiles", files, app.doc?.path ?? null);
    if (texts?.length) editorFor("main")?.insertAtPoint(event.clientX, event.clientY, texts.join("\n") + "\n");
  }
</script>

<div
  class="editor-host"
  class:hidden={!visible}
  class:dragging
  role="presentation"
  ondragovercapture={onDragOver}
  ondragleave={() => (dragging = false)}
  ondropcapture={onDrop}
  bind:this={host}
>
  <div id="editor"></div>
  <BacklinksPanel />
</div>

<style>
  .editor-host {
    position: relative;
    flex: 1;
    min-height: 0;
    background: var(--hc-bg);
  }
  .editor-host.hidden {
    display: none;
  }
  .editor-host.dragging::after {
    content: "";
    position: absolute;
    inset: 6px;
    border: 2px dashed rgba(var(--ui-accent-rgb), 0.6);
    border-radius: 10px;
    pointer-events: none;
  }
  .editor-host :global(.cm-editor) {
    height: 100%;
    user-select: text;
  }
  /* The backlinks panel (UI-44) sits under the text as a second flex row of the scroller. */
  .editor-host :global(.cm-scroller:has(> .hc-backlinks.shown)) {
    flex-wrap: wrap;
  }
</style>
