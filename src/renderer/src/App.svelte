<!-- The window: title bar, then sidebar | detail | inspector (REQUIREMENTS §11.1).
     The detail column (and with it the editor) is always mounted so the one
     CodeMirror instance survives vault switches; the welcome view covers it
     when no vault is open. -->
<script lang="ts">
  import { singlePane } from "@core/layout";
  import { app, rememberWidth } from "./lib/app.svelte";
  import { handleKeydown } from "./lib/commands";
  import { applyTheme, applySnippets } from "./lib/theme";
  import TitleBar from "./components/TitleBar.svelte";
  import PopupMenu from "./components/PopupMenu.svelte";
  import EditorHost from "./components/EditorHost.svelte";
  import Sidebar from "./components/sidebar/Sidebar.svelte";
  import Inspector from "./components/inspector/Inspector.svelte";
  import TabBar from "./components/detail/TabBar.svelte";
  import FormattingBar from "./components/detail/FormattingBar.svelte";
  import Breadcrumb from "./components/detail/Breadcrumb.svelte";
  import PaneTree from "./components/detail/PaneTree.svelte";
  import SyncConflictBanner from "./components/detail/SyncConflictBanner.svelte";
  import MissingBanner from "./components/detail/MissingBanner.svelte";
  import StatusBar from "./components/detail/StatusBar.svelte";
  import EmptyEditor from "./components/detail/EmptyEditor.svelte";
  import QuickOpen from "./components/overlays/QuickOpen.svelte";
  import Welcome from "./components/overlays/Welcome.svelte";
  import AlertDialog from "./components/overlays/AlertDialog.svelte";
  import Toast from "./components/overlays/Toast.svelte";
  import UpdatePrompt from "./components/overlays/UpdatePrompt.svelte";

  const vault = $derived(app.vault);
  const showChrome = $derived(!app.focusMode);
  const showSidebar = $derived(Boolean(vault) && showChrome && app.settings.showSidebar);
  const showInspector = $derived(Boolean(vault) && showChrome && app.settings.showInspector);
  const hasNote = $derived(Boolean(app.doc));
  /** The active tab shows a JSON Canvas file in the read-only viewer (UI-45). */
  const canvas = $derived(vault?.canvas ?? null);
  /** The active tab shows a `.base` file in the Base view (UI-46). */
  const base = $derived(vault?.base ?? null);
  /** The active tab shows a PDF or image attachment natively in-app. */
  const media = $derived(vault?.media ?? null);
  /** Stacked tabs (UI-48): the primary pane shows every tab as a column instead of the one editor. */
  const stacked = $derived(Boolean(vault?.stackTabs) && (vault?.tabs.some((tab) => tab.path !== null) ?? false));
  /** The pane tree (UI-40); the primary pane alone until a vault is open. */
  const layoutRoot = $derived(vault?.layout.root ?? singlePane().root);
  /** The primary pane's content, which the tree adopts. */
  let mainContent = $state<HTMLDivElement>();

  $effect(() => applyTheme(app.state.isDark, app.settings));
  // CSS snippets (§16.11) go in after every stylesheet, so they win on equal specificity.
  $effect(() => applySnippets(app.state.snippets));

  // Panel widths (UI-02): sidebar 200–400 (260), inspector 240–420 (250); kept in the app store so workspaces can save them (UI-49).
  function startResize(event: PointerEvent, which: "sidebar" | "inspector") {
    event.preventDefault();
    const startX = event.clientX;
    const start = which === "sidebar" ? app.sidebarWidth : app.inspectorWidth;
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const move = (e: PointerEvent) => {
      const delta = e.clientX - startX;
      if (which === "sidebar") app.sidebarWidth = Math.min(400, Math.max(200, start + delta));
      else app.inspectorWidth = Math.min(420, Math.max(240, start - delta));
    };
    const up = () => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      rememberWidth(which === "sidebar" ? "sidebarWidth" : "inspectorWidth", which === "sidebar" ? app.sidebarWidth : app.inspectorWidth);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
  }

  // Mouse back/forward buttons navigate the active tab.
  function onMouseUp(event: MouseEvent) {
    if (!vault) return;
    if (event.button === 3) window.holocronHost.call("goBack");
    if (event.button === 4) window.holocronHost.call("goForward");
  }
</script>

<svelte:window onkeydowncapture={handleKeydown} onmouseup={onMouseUp} />

<div class="window">
  <TitleBar />
  <div class="body">
    {#if showSidebar}
      <aside class="sidebar" style:width="{app.sidebarWidth}px">
        <Sidebar />
      </aside>
      <div
        class="resize-handle"
        role="separator"
        aria-orientation="vertical"
        title="Drag to resize · Double-click to reset"
        onpointerdown={(e) => startResize(e, "sidebar")}
        ondblclick={() => {
          app.sidebarWidth = 260;
          rememberWidth("sidebarWidth", 260);
        }}
      ></div>
    {/if}

    <main class="detail">
      {#if vault && showChrome}
        <TabBar />
        {#if app.settings.showFormattingBar && !app.readingView && hasNote}
          <FormattingBar />
        {/if}
        {#if hasNote || canvas || base || media}
          <Breadcrumb />
        {/if}
      {/if}
      {#if vault && app.doc?.isMissing}
        <MissingBanner />
      {/if}
      {#if vault?.syncConflicts.length}
        <SyncConflictBanner />
      {/if}
      <!-- The primary pane's content is made once, here, and moved into whichever leaf of the
           pane tree is the primary pane (PaneTree adopts it), so the editor is never re-created
           when the tree changes. It stays mounted, hidden, when a canvas, a base or stacked tabs show instead. -->
      <div class="main-content" class:primary-focused={layoutRoot.kind === "split" && app.pane === "main"} bind:this={mainContent}>
        <EditorHost visible={Boolean(vault) && hasNote && !stacked} />
        {#if vault && stacked}
          {#await import("./components/detail/StackedTabs.svelte") then { default: StackedTabs }}<StackedTabs />{/await}
        {:else if vault && canvas}
          {#await import("./components/detail/CanvasView.svelte") then { default: CanvasView }}<CanvasView {canvas} />{/await}
        {:else if vault && base}
          {#await import("./components/detail/BaseView.svelte") then { default: BaseView }}<BaseView {base} />{/await}
        {:else if vault && media}
          {#await import("./components/detail/MediaView.svelte") then { default: MediaView }}<MediaView {media} />{/await}
        {:else if vault && !hasNote}
          <EmptyEditor />
        {/if}
      </div>
      <div class="panes">
        <PaneTree node={layoutRoot} main={mainContent} />
      </div>
      {#if vault && showChrome}
        <StatusBar />
      {/if}
      <Toast />
    </main>

    {#if showInspector}
      <div
        class="resize-handle"
        role="separator"
        aria-orientation="vertical"
        title="Drag to resize · Double-click to reset"
        onpointerdown={(e) => startResize(e, "inspector")}
        ondblclick={() => {
          app.inspectorWidth = 280;
          rememberWidth("inspectorWidth", 280);
        }}
      ></div>
      <aside class="inspector" style:width="{app.inspectorWidth}px">
        <Inspector />
      </aside>
    {/if}

    {#if app.loaded && !vault}
      <Welcome />
    {/if}
  </div>
</div>

{#if app.quickOpen}<QuickOpen />{/if}
{#if app.composer}{#await import("./components/overlays/NoteComposer.svelte") then { default: NoteComposer }}<NoteComposer />{/await}{/if}
{#if app.templatePicker}{#await import("./components/overlays/TemplatePicker.svelte") then { default: TemplatePicker }}<TemplatePicker />{/await}{/if}
{#if app.settingsOpen}{#await import("./components/overlays/SettingsDialog.svelte") then { default: SettingsDialog }}<SettingsDialog />{/await}{/if}
{#if app.aboutOpen}{#await import("./components/overlays/AboutDialog.svelte") then { default: AboutDialog }}<AboutDialog />{/await}{/if}
{#if app.historyOpen && app.doc}{#await import("./components/overlays/HistorySheet.svelte") then { default: HistorySheet }}<HistorySheet />{/await}{/if}
{#if vault?.conflict}{#await import("./components/overlays/ConflictSheet.svelte") then { default: ConflictSheet }}<ConflictSheet />{/await}{/if}
{#if app.syncReview}{#await import("./components/overlays/SyncConflictSheet.svelte") then { default: SyncConflictSheet }}<SyncConflictSheet />{/await}{/if}
{#if app.graphOpen && vault}{#await import("./components/overlays/GraphView.svelte") then { default: GraphView }}<GraphView />{/await}{/if}
{#if app.vaultHealthOpen && vault}{#await import("./components/overlays/VaultHealthDialog.svelte") then { default: VaultHealthDialog }}<VaultHealthDialog />{/await}{/if}
{#if vault?.pendingDeletion}{#await import("./components/overlays/DeleteConfirm.svelte") then { default: DeleteConfirm }}<DeleteConfirm />{/await}{/if}
{#if app.renamingTag !== null && vault}{#await import("./components/overlays/RenameTagDialog.svelte") then { default: RenameTagDialog }}<RenameTagDialog />{/await}{/if}
{#if app.renamingAttachment !== null && vault}{#await import("./components/overlays/RenameAttachmentDialog.svelte") then { default: RenameAttachmentDialog }}<RenameAttachmentDialog />{/await}{/if}
{#if app.workspaceDialog && vault}{#await import("./components/overlays/WorkspaceDialog.svelte") then { default: WorkspaceDialog }}<WorkspaceDialog />{/await}{/if}
{#if vault?.attachmentCleanup}{#await import("./components/overlays/AttachmentCleanup.svelte") then { default: AttachmentCleanup }}<AttachmentCleanup />{/await}{/if}
{#if vault?.attachmentOrganise}{#await import("./components/overlays/OrganiseAttachments.svelte") then { default: OrganiseAttachments }}<OrganiseAttachments />{/await}{/if}
{#if vault?.attachmentConfirm}{#await import("./components/overlays/AttachmentConfirm.svelte") then { default: AttachmentConfirm }}<AttachmentConfirm />{/await}{/if}
{#if app.state.errorMessage}<AlertDialog />{/if}
<UpdatePrompt />
<PopupMenu />
<div class="sr-only" aria-live="polite">{vault?.toast?.message ?? ""}</div>

<style>
  .window {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }
  .body {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .sidebar {
    flex: none;
    min-width: 0;
    background: var(--ui-sidebar);
    display: flex;
    flex-direction: column;
  }
  .inspector {
    flex: none;
    min-width: 0;
    background: var(--ui-panel);
    display: flex;
    flex-direction: column;
  }
  .detail {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--ui-editor);
  }
  /* The pane tree (UI-40): the primary pane and any panes split off it. */
  .panes {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  /* Parked here between adoptions; shown once a leaf of the tree holds it. */
  .detail > .main-content {
    display: none;
  }
  :global(.main-slot > .main-content) {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  :global(.main-slot > .main-content.primary-focused) {
    box-shadow: inset 0 2px 0 rgba(var(--ui-accent-rgb), 0.55);
  }
  .resize-handle {
    flex: none;
    width: 1px;
    background: var(--ui-border);
    position: relative;
    z-index: 5;
    cursor: col-resize;
  }
  .resize-handle::after {
    content: "";
    position: absolute;
    inset: 0 -3px;
  }
  .resize-handle::before {
    content: "";
    position: absolute;
    inset: 0 -1px;
    background: var(--ui-accent);
    opacity: 0;
    pointer-events: none;
    transition: opacity 0.14s ease 0.08s;
  }
  .resize-handle:hover::before {
    opacity: 0.65;
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
</style>
