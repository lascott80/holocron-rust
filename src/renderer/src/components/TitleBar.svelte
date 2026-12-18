<!-- The custom title bar: logo, menu bar (REQUIREMENTS §12), back/forward,
     the note title with the vault as subtitle, and the toolbar buttons (UI-03).
     The system's minimize/maximize/close buttons are drawn over the right edge
     (titleBarOverlay), so the bar leaves room for them. -->
<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { ArrowLeft, ArrowRight, CalendarDays, FilePlus2, HeartPulse, Minus, PanelLeft, PanelLeftClose, PanelRight, PanelRightClose, Pin, PinOff, Search, Square, Waypoints, X } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import CalendarPopover from "./detail/CalendarPopover.svelte";
  import { app } from "../lib/app.svelte";
  import { commandById, menuEntries, menus, runCommand } from "../lib/commands";
  import { menu } from "../lib/menu.svelte";

  const appWindow = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window ? getCurrentWindow() : null;
  let openIndex = $state<number | null>(null);
  let titles = $state<HTMLButtonElement[]>([]);
  let windowFocused = $state(typeof document !== "undefined" ? document.hasFocus() : true);
  /** Alt was pressed alone: the next Alt release opens the menu bar. */
  let altArmed = false;

  const vault = $derived(app.vault);
  const quickOpenHint = $derived((void app.settings.hotkeys, commandById.get("quickOpen")?.shortcut ?? "Ctrl+O"));
  const sidebarHint = $derived((void app.settings.hotkeys, commandById.get("toggleSidebar")?.shortcut ?? "Ctrl+\\"));
  const inspectorHint = $derived((void app.settings.hotkeys, commandById.get("toggleInspector")?.shortcut ?? "Ctrl+Alt+I"));
  let calendarButton = $state<HTMLButtonElement>();
  let calendarOpen = $state(false);
  $effect(() => {
    if (!vault) calendarOpen = false;
  });
  // Go › Daily Notes Calendar (and the palette) open it too.
  $effect(() => {
    if (app.calendarRequest > 0) calendarOpen = true;
  });
  const shown = $derived(app.doc ?? vault?.canvas ?? vault?.base ?? vault?.media ?? null);
  const title = $derived(shown?.title ?? (vault ? vault.name : "Holocron"));
  const subtitle = $derived(shown && vault ? vault.name : "");

  function openMenu(index: number) {
    const element = titles[index];
    if (!element) return;
    openIndex = index;
    menu.openBelow(element, menuEntries(menus[index].items), {
      onNavigate: (direction) => openMenu((index + direction + menus.length) % menus.length),
      onClose: () => {
        if (openIndex === index) openIndex = null;
      },
    });
  }

  function onTitleClick(index: number) {
    if (openIndex === index) menu.close();
    else openMenu(index);
  }

  function onKeydown(event: KeyboardEvent) {
    altArmed = event.key === "Alt" && !event.ctrlKey && !event.shiftKey && !event.repeat;
  }

  function onKeyup(event: KeyboardEvent) {
    // Windows convention: tapping Alt opens the menu bar.
    if (event.key === "Alt" && altArmed && !menu.current) {
      event.preventDefault();
      openMenu(0);
    }
    altArmed = false;
  }
</script>

<svelte:window
  onkeydowncapture={onKeydown}
  onkeyup={onKeyup}
  onpointerdown={() => (altArmed = false)}
  onfocus={() => (windowFocused = true)}
  onblur={() => (windowFocused = false)}
/>

<header class="titlebar" class:focus-hidden={app.focusMode} class:unfocused={!windowFocused} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region><Logo size={18} /></div>
  <nav class="menubar" aria-label="Menu bar">
    {#each menus as item, index (item.title)}
      <button
        class="menu-title"
        class:open={openIndex === index}
        data-menu-trigger
        bind:this={titles[index]}
        onpointerdown={(event) => {
          event.preventDefault();
          onTitleClick(index);
        }}
        onpointerenter={() => openIndex !== null && openIndex !== index && openMenu(index)}
      >
        {item.title}
      </button>
    {/each}
  </nav>

  {#if vault}
    <div class="nav-buttons">
      <button
        class="icon-button"
        class:active={app.settings.showSidebar}
        title="Show or hide the sidebar ({sidebarHint})"
        aria-label={app.settings.showSidebar ? "Hide sidebar" : "Show sidebar"}
        aria-pressed={app.settings.showSidebar}
        onclick={() => runCommand("toggleSidebar")}
      >
        {#if app.settings.showSidebar}<PanelLeftClose size={16} />{:else}<PanelLeft size={16} />{/if}
      </button>
      <button class="icon-button" title="Back (Alt+Left)" aria-label="Back" disabled={!vault.canGoBack} onclick={() => runCommand("back")}>
        <ArrowLeft size={16} />
      </button>
      <button class="icon-button" title="Forward (Alt+Right)" aria-label="Forward" disabled={!vault.canGoForward} onclick={() => runCommand("forward")}>
        <ArrowRight size={16} />
      </button>
    </div>
  {/if}

  <div class="title-slot" data-tauri-drag-region>
    {#if vault}
      <button class="command-pill" title="{shown?.path ? `${shown.path} — ` : ''}Quick Open ({quickOpenHint})" aria-label="Quick Open" onclick={() => runCommand("quickOpen")}>
        <Search size={13} class="pill-icon" />
        <span class="title-main">{title}</span>
        {#if subtitle}<span class="title-sep" aria-hidden="true">·</span><span class="title-sub">{subtitle}</span>{/if}
        <span class="keycap pill-key">{quickOpenHint}</span>
      </button>
    {:else}
      <div class="title">
        <span class="title-main">{title}</span>
      </div>
    {/if}
  </div>

  {#if vault}
    <div class="tools">
      <button
        class="icon-button"
        class:active={calendarOpen}
        bind:this={calendarButton}
        title="Daily notes — click for the calendar, Ctrl+Shift+D for today"
        aria-label="Daily notes calendar"
        aria-haspopup="dialog"
        aria-expanded={calendarOpen}
        onclick={() => (calendarOpen = !calendarOpen)}
        onauxclick={(event) => event.button === 1 && runCommand("today")}
      >
        <CalendarDays size={16} />
      </button>
      <button class="icon-button" title="Graph View (Ctrl+G)" aria-label="Graph View" onclick={() => runCommand("graphView")}>
        <Waypoints size={16} />
      </button>
      <button class="icon-button" title="Vault Health Audit" aria-label="Vault Health Audit" onclick={() => runCommand("vaultHealth")}>
        <HeartPulse size={16} />
      </button>
      <button
        class="icon-button"
        class:active={Boolean(app.state.alwaysOnTop)}
        title={app.state.alwaysOnTop ? "Unpin window from top" : "Pin window always on top (Meeting Mode)"}
        aria-label="Always on top"
        aria-pressed={Boolean(app.state.alwaysOnTop)}
        onclick={() => runCommand("toggleAlwaysOnTop")}
      >
        {#if app.state.alwaysOnTop}<PinOff size={15} />{:else}<Pin size={15} />{/if}
      </button>
      <button class="icon-button" title="New Note (Ctrl+N)" aria-label="New Note" onclick={() => runCommand("newNote")}>
        <FilePlus2 size={16} />
      </button>
      <button
        class="icon-button"
        class:active={app.settings.showInspector}
        title="Show or hide the inspector ({inspectorHint})"
        aria-label={app.settings.showInspector ? "Hide inspector" : "Show inspector"}
        aria-pressed={app.settings.showInspector}
        onclick={() => runCommand("toggleInspector")}
      >
        {#if app.settings.showInspector}<PanelRightClose size={16} />{:else}<PanelRight size={16} />{/if}
      </button>
    </div>
  {/if}

  <div class="window-controls" aria-label="Window controls">
    <button class="win-btn" title="Minimize" aria-label="Minimize" onclick={() => appWindow?.minimize()}>
      <Minus size={14} strokeWidth={1.75} />
    </button>
    <button class="win-btn" title="Maximize" aria-label="Maximize" onclick={() => appWindow?.toggleMaximize()}>
      <Square size={11} strokeWidth={1.75} />
    </button>
    <button class="win-btn win-close" title="Close" aria-label="Close" onclick={() => appWindow?.close()}>
      <X size={14} strokeWidth={1.75} />
    </button>
  </div>
</header>

{#if calendarOpen && vault}
  <CalendarPopover anchor={calendarButton} onclose={() => (calendarOpen = false)} />
{/if}

<style>
  .titlebar {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 40px;
    flex: none;
    /* Flush on the right so native-styled window controls sit in the top-right corner. */
    padding: 0 0 0 10px;
    /* The theme's title-bar colour (main paints the window buttons' overlay the same). */
    background: var(--ui-titlebar, var(--ui-sidebar));
    border-bottom: 1px solid var(--ui-border);
    -webkit-app-region: drag;
    /* Hovers here use the title bar's own hover colour. */
    --ui-chip: var(--ui-titlebar-hover);
    transition: background-color 0.18s ease, border-color 0.18s ease;
  }
  .titlebar > :global(*:not(.title-slot)) {
    -webkit-app-region: no-drag;
  }
  .titlebar.unfocused > :global(*) {
    opacity: 0.62;
  }
  .titlebar > :global(*) {
    transition: opacity 0.16s ease;
  }
  .brand {
    display: flex;
    padding: 0 6px 0 2px;
  }
  .menubar {
    display: flex;
    gap: 1px;
  }
  .menu-title {
    height: 28px;
    padding: 0 9px;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-2);
    font-size: 12.5px;
    transition: background-color 0.1s, color 0.1s;
  }
  .menu-title:hover,
  .menu-title.open {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .nav-buttons {
    display: flex;
    gap: 2px;
    margin-left: 6px;
  }
  .title-slot {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0 8px;
    -webkit-app-region: drag;
  }
  .title {
    display: flex;
    align-items: baseline;
    justify-content: center;
    gap: 8px;
    min-width: 0;
    overflow: hidden;
  }
  .command-pill {
    -webkit-app-region: no-drag;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 26px;
    max-width: min(440px, 100%);
    min-width: 140px;
    padding: 0 8px 0 10px;
    border: 1px solid var(--ui-border);
    border-radius: 7px;
    background: color-mix(in srgb, var(--ui-editor) 58%, transparent);
    color: var(--ui-text-2);
    font-size: 12px;
    overflow: hidden;
    transition: background-color 0.12s, border-color 0.12s, color 0.12s;
  }
  .command-pill:hover {
    background: var(--ui-chip);
    border-color: var(--ui-strong-border);
    color: var(--ui-text);
  }
  .command-pill :global(.pill-icon) {
    flex: none;
    color: var(--ui-text-3);
  }
  .command-pill:hover :global(.pill-icon) {
    color: var(--ui-text-2);
  }
  .title-main {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ui-text);
  }
  .title-sep {
    flex: none;
    color: var(--ui-faint);
  }
  .title-sub {
    flex: 0 1 auto;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: var(--ui-text-3);
  }
  .pill-key {
    margin-left: auto;
    flex: none;
    height: 16px;
    font-size: 10px;
    opacity: 0.78;
  }
  .tools {
    display: flex;
    gap: 2px;
    margin-right: 4px;
  }
  .window-controls {
    display: flex;
    height: 100%;
    flex: none;
    margin-left: 2px;
  }
  .win-btn {
    width: 46px;
    height: 100%;
    border: 0;
    background: transparent;
    color: var(--ui-text-2);
    display: flex;
    align-items: center;
    justify-content: center;
    transition: background-color 0.1s, color 0.1s;
  }
  .win-btn:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .win-btn.win-close:hover {
    background: #c42b1c;
    color: #ffffff;
  }
  .titlebar.focus-hidden {
    background: var(--ui-editor);
    border-bottom-color: transparent;
  }
  .titlebar.focus-hidden .brand,
  .titlebar.focus-hidden .menubar,
  .titlebar.focus-hidden .nav-buttons,
  .titlebar.focus-hidden .command-pill,
  .titlebar.focus-hidden .tools {
    opacity: 0;
    pointer-events: none;
  }
  .titlebar.focus-hidden:hover,
  .titlebar.focus-hidden:focus-within {
    background: var(--ui-titlebar, var(--ui-sidebar));
    border-bottom-color: var(--ui-border);
  }
  .titlebar.focus-hidden:hover .brand,
  .titlebar.focus-hidden:hover .menubar,
  .titlebar.focus-hidden:hover .nav-buttons,
  .titlebar.focus-hidden:hover .command-pill,
  .titlebar.focus-hidden:hover .tools,
  .titlebar.focus-hidden:focus-within .brand,
  .titlebar.focus-hidden:focus-within .menubar,
  .titlebar.focus-hidden:focus-within .nav-buttons,
  .titlebar.focus-hidden:focus-within .command-pill,
  .titlebar.focus-hidden:focus-within .tools {
    opacity: 1;
    pointer-events: auto;
  }
</style>
