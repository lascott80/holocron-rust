<!-- The strip of open tabs above the editor (UI-04). Tabs share the width
     (120–240 px each) and scroll horizontally; middle-click closes, drag
     reorders, right-click offers the close/show commands. -->
<script lang="ts">
  import { Pin, Plus, SquareDashedPlus, TriangleAlert, X } from "@lucide/svelte";
  import { tick } from "svelte";
  import type { TabView } from "@shared/ipc";
  import { app } from "../../lib/app.svelte";
  import { run } from "../../lib/host";
  import { menu, type MenuEntry } from "../../lib/menu.svelte";

  const TAB_TYPE = "application/x-holocron-tab";

  const tabs = $derived(app.vault?.tabs ?? []);
  const activeId = $derived(app.vault?.activeTabId ?? null);

  let strip = $state<HTMLDivElement>();
  let available = $state(0);
  let fadeLeft = $state(false);
  let fadeRight = $state(false);
  const tabWidth = $derived(Math.min(240, Math.max(120, (available - 12) / Math.max(tabs.length, 1) - 2)));

  let hovered = $state<string | null>(null);
  let dragging = $state<string | null>(null);
  let dropTarget = $state<string | null>(null);

  const indexOf = (id: string | null) => tabs.findIndex((tab) => tab.id === id);
  /** moveTab lands the tab where the target was: after it when moving right, before it when moving left. */
  const dropAfter = $derived(dragging !== null && dropTarget !== null && indexOf(dragging) < indexOf(dropTarget));

  function updateOverflow() {
    if (!strip) return;
    fadeLeft = strip.scrollLeft > 4;
    fadeRight = strip.scrollLeft + strip.clientWidth < strip.scrollWidth - 4;
  }

  // Keep the active tab in view and refresh edge fades.
  $effect(() => {
    const id = activeId;
    void tabs.length;
    void available;
    void tick().then(() => {
      const element = strip?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(id ?? "")}"]`);
      element?.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
      updateOverflow();
    });
  });

  function onWheel(event: WheelEvent) {
    if (!strip || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
    strip.scrollLeft += event.deltaY;
    updateOverflow();
  }

  function onTabKeydown(event: KeyboardEvent, tab: TabView) {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      run("activateTab", tab.id);
      return;
    }
    const index = indexOf(tab.id);
    let next = -1;
    if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
    else if (event.key === "ArrowLeft") next = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    if (next >= 0 && tabs[next]) {
      event.preventDefault();
      const target = tabs[next]!;
      run("activateTab", target.id);
      void tick().then(() => strip?.querySelector<HTMLElement>(`[data-tab-id="${CSS.escape(target.id)}"]`)?.focus());
    }
  }

  function onAuxClick(event: MouseEvent, tab: TabView) {
    if (event.button !== 1) return;
    event.preventDefault();
    run("closeTab", tab.id);
  }

  function onContextMenu(event: MouseEvent, tab: TabView) {
    const index = indexOf(tab.id);
    const others = tabs.filter((other) => other.id !== tab.id && !other.pinned);
    const toTheRight = tabs.slice(index + 1).filter((other) => !other.pinned);
    const entries: MenuEntry[] = [
      { label: "Open to the Right", disabled: !tab.path, run: () => tab.path && run("openInSplit", tab.path, "row") },
      { label: "Open Below", disabled: !tab.path, run: () => tab.path && run("openInSplit", tab.path, "column") },
      { label: tab.pinned ? "Unpin Tab" : "Pin Tab", disabled: !tab.path, run: () => run("togglePinTab", tab.id) },
      "-",
      { label: "Close Tab", shortcut: tab.id === activeId ? "Ctrl+W" : undefined, disabled: tab.pinned, run: () => run("closeTab", tab.id) },
      { label: "Close Other Tabs", disabled: others.length === 0, run: () => run("closeOtherTabs", tab.id) },
      { label: "Close Tabs to the Right", disabled: toTheRight.length === 0, run: () => run("closeTabsToTheRight", tab.id) },
    ];
    const path = tab.path;
    if (path) {
      const bookmarked = app.vault?.bookmarks.includes(path) ?? false;
      entries.push("-", { label: bookmarked ? "Remove Bookmark" : "Add Bookmark", run: () => run("toggleBookmark", path) }, { label: "Show in File Explorer", run: () => run("showInFolder", path) });
    }
    menu.openAt(event, entries);
  }

  function onDragStart(event: DragEvent, tab: TabView) {
    if (!event.dataTransfer) return;
    dragging = tab.id;
    event.dataTransfer.effectAllowed = "move";
    event.dataTransfer.setData(TAB_TYPE, tab.id);
  }

  function onDragOver(event: DragEvent, tab: TabView) {
    if (!event.dataTransfer?.types.includes(TAB_TYPE)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    dropTarget = dragging === tab.id ? null : tab.id;
  }

  function onDrop(event: DragEvent, tab: TabView) {
    const id = event.dataTransfer?.getData(TAB_TYPE);
    if (!id) return;
    event.preventDefault();
    if (id !== tab.id) run("moveTab", id, tab.id);
    endDrag();
  }

  function endDrag() {
    dragging = null;
    dropTarget = null;
  }
</script>

<div class="tab-bar">
  <div
    class="strip"
    class:fade-left={fadeLeft}
    class:fade-right={fadeRight}
    role="tablist"
    tabindex="-1"
    aria-label="Open tabs"
    bind:this={strip}
    bind:clientWidth={available}
    onwheel={onWheel}
    onscroll={updateOverflow}
    ondblclick={(event) => event.target === strip && run("newTab")}
  >
    {#each tabs as tab (tab.id)}
      {@const isActive = tab.id === activeId}
      {@const isHovered = hovered === tab.id}
      <div
        class="tab"
        class:active={isActive}
        class:pinned={tab.pinned}
        class:dragging={dragging === tab.id}
        class:drop-before={dropTarget === tab.id && !dropAfter}
        class:drop-after={dropTarget === tab.id && dropAfter}
        style:width="{tabWidth}px"
        role="tab"
        tabindex={isActive ? 0 : -1}
        aria-selected={isActive}
        title={tab.path ?? undefined}
        data-tab-id={tab.id}
        draggable="true"
        onclick={() => run("activateTab", tab.id)}
        onkeydown={(event) => onTabKeydown(event, tab)}
        onmousedown={(event) => event.button === 1 && event.preventDefault()}
        onauxclick={(event) => onAuxClick(event, tab)}
        oncontextmenu={(event) => onContextMenu(event, tab)}
        onpointerenter={() => (hovered = tab.id)}
        onpointerleave={() => hovered === tab.id && (hovered = null)}
        ondragstart={(event) => onDragStart(event, tab)}
        ondragover={(event) => onDragOver(event, tab)}
        ondragleave={() => dropTarget === tab.id && (dropTarget = null)}
        ondrop={(event) => onDrop(event, tab)}
        ondragend={endDrag}
      >
        {#if !tab.path}
          <span class="new-icon"><SquareDashedPlus size={13} /></span>
        {/if}
        <span class="title">{tab.title || "New Tab"}</span>
        <span class="trailing">
          {#if tab.pinned}
            <button
              class="close pin"
              tabindex="-1"
              aria-label="Unpin {tab.title}"
              title="Pinned — click to unpin"
              draggable="false"
              onclick={(event) => {
                event.stopPropagation();
                run("togglePinTab", tab.id);
              }}
            >
              <Pin size={11} strokeWidth={2.2} />
              {#if tab.isDirty}<span class="dot small" aria-label="Unsaved changes"></span>{/if}
            </button>
          {:else if isHovered}
            <button
              class="close"
              tabindex="-1"
              aria-label="Close {tab.title}"
              title="Close (Ctrl+W)"
              draggable="false"
              onclick={(event) => {
                event.stopPropagation();
                run("closeTab", tab.id);
              }}
            >
              <X size={12} strokeWidth={2.4} />
            </button>
          {:else if tab.hasWarning}
            <span class="warning" aria-label="Needs attention"><TriangleAlert size={12} strokeWidth={2.2} /></span>
          {:else if tab.isDirty}
            <span class="dot" aria-label="Unsaved changes"></span>
          {:else if isActive}
            <button
              class="close"
              tabindex="-1"
              aria-label="Close {tab.title}"
              title="Close (Ctrl+W)"
              draggable="false"
              onclick={(event) => {
                event.stopPropagation();
                run("closeTab", tab.id);
              }}
            >
              <X size={12} strokeWidth={2.4} />
            </button>
          {/if}
        </span>
      </div>
    {/each}
  </div>
  <button class="icon-button new-tab" title="New Tab (Ctrl+T)" aria-label="New Tab" onclick={() => run("newTab")}>
    <Plus size={15} />
  </button>
</div>

<style>
  .tab-bar {
    display: flex;
    align-items: stretch;
    height: 36px;
    flex: none;
    background: var(--ui-sidebar);
    /* The bottom line sits under the tabs, so the active tab covers it. */
    box-shadow: inset 0 -1px 0 var(--ui-border);
  }
  .strip {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: flex-end;
    gap: 2px;
    padding: 0 6px;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
  }
  .strip::-webkit-scrollbar {
    display: none;
  }
  .strip.fade-left {
    mask-image: linear-gradient(90deg, transparent, #000 18px);
  }
  .strip.fade-right {
    mask-image: linear-gradient(90deg, #000 calc(100% - 18px), transparent);
  }
  .strip.fade-left.fade-right {
    mask-image: linear-gradient(90deg, transparent, #000 18px, #000 calc(100% - 18px), transparent);
  }
  .tab {
    position: relative;
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 4px 0 10px;
    border: 1px solid transparent;
    border-bottom: 0;
    border-radius: 7px 7px 0 0;
    color: var(--ui-text-2);
    font-size: 13px;
    transition: background-color 0.1s, color 0.1s;
  }
  .tab:hover:not(.active) {
    background: var(--ui-chip);
  }
  .tab.active {
    background: var(--ui-editor);
    border-color: var(--ui-border);
    color: var(--ui-text);
    font-weight: 600;
  }
  .tab.active::after {
    content: "";
    position: absolute;
    top: -1px;
    left: 8px;
    right: 8px;
    height: 2px;
    border-radius: 0 0 2px 2px;
    background: var(--ui-accent);
  }
  .tab:focus-visible {
    outline-offset: -2px;
  }
  .tab.dragging {
    opacity: 0.55;
  }
  .tab.drop-before::before,
  .tab.drop-after::before {
    content: "";
    position: absolute;
    top: 3px;
    bottom: 3px;
    width: 2px;
    border-radius: 1px;
    background: var(--ui-accent);
  }
  .tab.drop-before::before {
    left: -2px;
  }
  .tab.drop-after::before {
    right: -2px;
  }
  .new-icon {
    display: inline-flex;
    flex: none;
    color: var(--ui-text-3);
  }
  .active .new-icon {
    color: var(--ui-text-2);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .trailing {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
  }
  .close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--ui-text-2);
  }
  .close:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .tab:not(.active) .close:hover {
    background: color-mix(in srgb, var(--ui-chip) 60%, var(--ui-strong-border));
  }
  .warning {
    display: inline-flex;
    color: var(--ui-warning);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ui-accent);
  }
  .pin {
    position: relative;
    color: var(--ui-text-3);
  }
  .tab.active .pin {
    color: var(--ui-accent);
  }
  .dot.small {
    position: absolute;
    right: 1px;
    bottom: 1px;
    width: 5px;
    height: 5px;
  }
  .new-tab {
    flex: none;
    align-self: center;
    width: 28px;
    height: 26px;
    margin: 2px 8px 0 2px;
  }
</style>
