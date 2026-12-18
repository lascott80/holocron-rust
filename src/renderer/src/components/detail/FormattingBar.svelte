<!-- The formatting bar above the editor (UI-06). Responsive priority overflow,
     live heading pill, rich popovers, contextual table/list tools, styled
     keycap tooltips, and roving arrow-key navigation. -->
<script lang="ts">
  import { onMount } from "svelte";
  import {
    ArrowDownWideNarrow,
    BetweenHorizontalEnd,
    BetweenVerticalEnd,
    Bold,
    Braces,
    ChevronDown,
    CircleQuestionMark,
    Code,
    Ellipsis,
    Highlighter,
    Italic,
    Link,
    List,
    ListChecks,
    ListIndentDecrease,
    ListIndentIncrease,
    ListOrdered,
    MessageSquareWarning,
    Minus,
    Plus,
    Redo2,
    RemoveFormatting,
    Sparkles,
    Strikethrough,
    Table,
    TextAlignCenter,
    TextAlignEnd,
    TextAlignStart,
    TextQuote,
    Trash,
    Undo2,
  } from "@lucide/svelte";
  import type { Component } from "svelte";
  import Popover from "./Popover.svelte";
  import TableSizePicker from "./TableSizePicker.svelte";
  import CheatSheet from "./CheatSheet.svelte";
  import HeadingPicker from "./HeadingPicker.svelte";
  import CalloutPicker from "./CalloutPicker.svelte";
  import CodeLangPicker from "./CodeLangPicker.svelte";
  import LinkPicker from "./LinkPicker.svelte";
  import InsertBlockPicker from "./InsertBlockPicker.svelte";
  import { app } from "../../lib/app.svelte";
  import { commandById, runCommand } from "../../lib/commands";
  import { editor } from "../../lib/host";
  import { menu, type MenuEntry } from "../../lib/menu.svelte";

  const activeSet = $derived(new Set(app.activeFormats));

  const activeHeadingLevel = $derived.by(() => {
    for (let lvl = 1; lvl <= 6; lvl++) {
      if (activeSet.has(`heading${lvl}`)) return lvl;
    }
    return 0;
  });

  const inTable = $derived(activeSet.has("table"));
  const inList = $derived(activeSet.has("list") && !inTable);
  const inTask = $derived(activeSet.has("task") && !inTable);

  interface ToolDef {
    id: string;
    title: string;
    markdown?: string;
    shortcut?: string;
    icon: Component<{ size?: number; strokeWidth?: number }>;
  }

  // Responsive width tracking
  let barEl = $state<HTMLDivElement>();
  let barWidth = $state(960);

  onMount(() => {
    if (!barEl) return;
    barWidth = barEl.clientWidth || 960;
    const ro = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect.width;
      if (w) barWidth = w;
    });
    ro.observe(barEl);
    return () => ro.disconnect();
  });

  const isCompact = $derived(app.settings.formattingBarDensity === "compact");
  // Reserve width when a contextual pill group (table or list) is visible.
  const contextReserve = $derived(inTable ? 236 : inList ? (inTask ? 114 : 82) : 0);
  const availWidth = $derived(Math.max(0, barWidth - contextReserve));

  // Responsive visibility tiers
  const showUndoRedo = $derived(!isCompact && availWidth >= 560);
  const showInlineExtras = $derived(!isCompact && availWidth >= 510); // strikethrough, highlight, code
  const showClearFormat = $derived(!isCompact && availWidth >= 740);
  const showQuote = $derived(!isCompact && availWidth >= 600);
  const showCodeCallout = $derived(!isCompact && availWidth >= 675);
  const showDivider = $derived(!isCompact && availWidth >= 795);
  const showTidy = $derived(!isCompact && availWidth >= 855);

  const inlineCore: ToolDef[] = [
    { id: "bold", title: "Bold", markdown: "**text**", icon: Bold },
    { id: "italic", title: "Italic", markdown: "*text*", icon: Italic },
  ];
  const inlineExtras: ToolDef[] = [
    { id: "strikethrough", title: "Strikethrough", markdown: "~~text~~", icon: Strikethrough },
    { id: "highlight", title: "Highlight", markdown: "==text==", icon: Highlighter },
    { id: "code", title: "Inline Code", markdown: "`code`", icon: Code },
  ];
  const listCore: ToolDef[] = [
    { id: "bulletList", title: "Bulleted List", markdown: "- item", icon: List },
    { id: "numberedList", title: "Numbered List", markdown: "1. item", icon: ListOrdered },
    { id: "task", title: "Checklist", markdown: "- [ ] task", icon: ListChecks },
  ];

  // Track which items are currently folded into the overflow menu
  const hiddenIds = $derived.by(() => {
    const ids: string[] = [];
    if (!showInlineExtras) ids.push("strikethrough", "highlight", "code");
    if (!showClearFormat) ids.push("clearFormatting");
    if (!showQuote) ids.push("quote");
    if (!showCodeCallout) ids.push("codeBlock", "callout");
    if (!showDivider) ids.push("divider");
    if (!showTidy) ids.push("tidyNote");
    if (!showUndoRedo) ids.push("undo", "redo");
    return ids;
  });

  const hasOverflow = $derived(hiddenIds.length > 0);
  const overflowHasActive = $derived(hiddenIds.some((id) => activeSet.has(id)));

  // Active popover management (only one open at a time)
  type OpenPopover = null | "heading" | "link" | "code" | "callout" | "table" | "insert" | "help";
  let openPopover = $state<OpenPopover>(null);
  let moreOpen = $state(false);
  let linkInitialLabel = $state("");

  let headingButton = $state<HTMLButtonElement>();
  let linkButton = $state<HTMLButtonElement>();
  let codeButton = $state<HTMLButtonElement>();
  let calloutButton = $state<HTMLButtonElement>();
  let tableButton = $state<HTMLButtonElement>();
  let insertButton = $state<HTMLButtonElement>();
  let moreButton = $state<HTMLButtonElement>();
  let helpButton = $state<HTMLButtonElement>();

  function togglePopover(kind: Exclude<OpenPopover, null>) {
    hideTooltip();
    if (moreOpen) menu.close();
    if (openPopover === kind) {
      openPopover = null;
      return;
    }
    if (kind === "link") {
      linkInitialLabel = editor()?.getSelection().text ?? "";
    }
    openPopover = kind;
  }

  function closePopovers() {
    openPopover = null;
  }

  function openMoreMenu() {
    hideTooltip();
    closePopovers();
    if (moreOpen) {
      menu.close();
      return;
    }
    if (!moreButton) return;
    moreOpen = true;
    const entries: MenuEntry[] = [];
    const pushCmd = (id: string, fallbackTitle: string) => {
      const cmd = commandById.get(id);
      entries.push({
        label: cmd?.title ?? fallbackTitle,
        shortcut: cmd?.shortcut,
        checked: activeSet.has(id),
        run: () => runCommand(id),
      });
    };

    if (!showInlineExtras) {
      pushCmd("strikethrough", "Strikethrough");
      pushCmd("highlight", "Highlight");
      pushCmd("code", "Inline Code");
    }
    if (!showClearFormat) {
      pushCmd("clearFormatting", "Clear Formatting");
    }
    if (!showQuote || !showCodeCallout || !showDivider) {
      if (entries.length) entries.push("-");
      if (!showQuote) pushCmd("quote", "Quote");
      if (!showCodeCallout) {
        pushCmd("codeBlock", "Code Block");
        pushCmd("callout", "Callout");
      }
      if (!showDivider) pushCmd("divider", "Divider");
    }
    if (!showTidy || !showUndoRedo) {
      if (entries.length) entries.push("-");
      if (!showTidy) pushCmd("tidyNote", "Tidy Note");
      if (!showUndoRedo) {
        pushCmd("undo", "Undo");
        pushCmd("redo", "Redo");
      }
    }

    menu.openBelow(moreButton, entries, { onClose: () => (moreOpen = false) });
  }

  // Popover pick handlers
  function pickHeading(level: number) {
    closePopovers();
    runCommand(`heading${level}`);
  }

  function pickWebLink(url: string, label: string) {
    closePopovers();
    editor()?.insertLink?.(url, label);
    editor()?.focus();
  }

  function pickWikilink() {
    closePopovers();
    runCommand("wikilink");
  }

  function pickCodeLanguage(lang: string) {
    closePopovers();
    editor()?.insertCodeBlock?.(lang);
    editor()?.focus();
  }

  function pickCallout(type: string, collapsible: boolean) {
    closePopovers();
    editor()?.insertCallout?.(type, collapsible);
    editor()?.focus();
  }

  function insertTable(bodyRows: number, columns: number) {
    closePopovers();
    editor()?.insertTable(bodyRows, columns);
    editor()?.focus();
  }

  function pickBlock(kind: string) {
    closePopovers();
    editor()?.insertBlock?.(kind);
    editor()?.focus();
  }

  function pickTemplate() {
    closePopovers();
    app.templatePicker = "insert";
  }

  function pickAttachment() {
    closePopovers();
    void app.attachFiles();
  }

  // Styled keycap tooltip state
  interface TipState {
    title: string;
    markdown?: string;
    keys: string[];
    x: number;
    y: number;
    align: "start" | "center" | "end";
  }
  let tip = $state<TipState | null>(null);
  let tipTimer: ReturnType<typeof setTimeout> | null = null;
  let lastTipClosedAt = 0;

  function parseKeys(shortcut?: string): string[] {
    if (!shortcut) return [];
    return shortcut.split("+").filter(Boolean);
  }

  function showTooltip(el: HTMLElement, title: string, markdown?: string, shortcut?: string) {
    if (openPopover || moreOpen) return;
    if (tipTimer) clearTimeout(tipTimer);
    const delay = Date.now() - lastTipClosedAt < 280 ? 0 : 260;
    const render = () => {
      if (!el.isConnected || openPopover || moreOpen) return;
      const r = el.getBoundingClientRect();
      const mid = r.left + r.width / 2;
      const align: TipState["align"] =
        mid < 130 ? "start" : mid > window.innerWidth - 130 ? "end" : "center";
      const x =
        align === "start" ? Math.max(8, r.left) : align === "end" ? Math.min(window.innerWidth - 8, r.right) : mid;
      tip = {
        title,
        markdown,
        keys: parseKeys(shortcut),
        x,
        y: r.bottom + 7,
        align,
      };
    };
    if (delay === 0) render();
    else tipTimer = setTimeout(render, delay);
  }

  function hideTooltip() {
    if (tipTimer) {
      clearTimeout(tipTimer);
      tipTimer = null;
    }
    if (tip) {
      tip = null;
      lastTipClosedAt = Date.now();
    }
  }

  interface TipParams {
    title: string;
    markdown?: string;
    commandId?: string;
    shortcut?: string;
  }

  function tooltip(node: HTMLElement, initial: TipParams) {
    let params = initial;
    const enter = () => {
      const sc = params.shortcut ?? (params.commandId ? commandById.get(params.commandId)?.shortcut : undefined);
      showTooltip(node, params.title, params.markdown, sc);
    };
    node.addEventListener("mouseenter", enter);
    node.addEventListener("mouseleave", hideTooltip);
    node.addEventListener("focus", enter);
    node.addEventListener("blur", hideTooltip);
    return {
      update(next: TipParams) {
        params = next;
      },
      destroy() {
        node.removeEventListener("mouseenter", enter);
        node.removeEventListener("mouseleave", hideTooltip);
        node.removeEventListener("focus", enter);
        node.removeEventListener("blur", hideTooltip);
      },
    };
  }

  // Roving keyboard navigation across visible buttons in the toolbar
  function onToolbarKeydown(event: KeyboardEvent) {
    if (!barEl) return;
    if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
    const buttons = [...barEl.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    if (!buttons.length) return;
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (current < 0) return;
    event.preventDefault();
    let next = current;
    if (event.key === "ArrowRight") next = (current + 1) % buttons.length;
    else if (event.key === "ArrowLeft") next = (current - 1 + buttons.length) % buttons.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = buttons.length - 1;
    buttons[next]?.focus();
  }

  const headingShortcut = $derived((commandById.get("heading1")?.shortcut ?? "Ctrl+Alt+1").replace(/1$/, "1–6"));

  /** Toolbar buttons don't take focus from the editor. */
  const keepFocus = (event: MouseEvent) => event.preventDefault();
</script>

{#snippet formatBtn(button: ToolDef)}
  <button
    type="button"
    class="format-button"
    class:active={activeSet.has(button.id)}
    aria-pressed={activeSet.has(button.id)}
    aria-label={button.title}
    use:tooltip={{ title: button.title, markdown: button.markdown, commandId: button.id, shortcut: button.shortcut }}
    onmousedown={keepFocus}
    onclick={() => {
      hideTooltip();
      runCommand(button.id);
    }}
  >
    <button.icon size={15} strokeWidth={1.9} />
  </button>
{/snippet}

<div
  class="formatting-bar"
  class:compact={isCompact}
  role="toolbar"
  tabindex="-1"
  aria-label="Formatting"
  bind:this={barEl}
  onkeydown={onToolbarKeydown}
>
  {#if showUndoRedo}
    <div class="group">
      <button
        type="button"
        class="format-button"
        aria-label="Undo"
        use:tooltip={{ title: "Undo", commandId: "undo" }}
        onmousedown={keepFocus}
        onclick={() => { hideTooltip(); runCommand("undo"); }}
      >
        <Undo2 size={14} strokeWidth={1.9} />
      </button>
      <button
        type="button"
        class="format-button"
        aria-label="Redo"
        use:tooltip={{ title: "Redo", commandId: "redo" }}
        onmousedown={keepFocus}
        onclick={() => { hideTooltip(); runCommand("redo"); }}
      >
        <Redo2 size={14} strokeWidth={1.9} />
      </button>
    </div>
    <div class="separator"></div>
  {/if}

  <!-- Live Heading / Paragraph pill -->
  <div class="group">
    <button
      type="button"
      class="format-button pill-btn heading-pill"
      class:open={openPopover === "heading"}
      class:active={activeHeadingLevel > 0}
      aria-label="Text style"
      aria-haspopup="menu"
      aria-expanded={openPopover === "heading"}
      use:tooltip={{ title: activeHeadingLevel ? `Heading ${activeHeadingLevel}` : "Paragraph", markdown: "# … ######", shortcut: headingShortcut }}
      bind:this={headingButton}
      onmousedown={keepFocus}
      onclick={() => togglePopover("heading")}
    >
      <span class="heading-label">{activeHeadingLevel ? `H${activeHeadingLevel}` : "¶"}</span>
      <ChevronDown size={11} strokeWidth={2.2} />
    </button>
  </div>

  <div class="separator"></div>

  <!-- Inline formatting -->
  <div class="group">
    {#each inlineCore as button (button.id)}{@render formatBtn(button)}{/each}
    {#if showInlineExtras}
      {#each inlineExtras as button (button.id)}{@render formatBtn(button)}{/each}
    {/if}
    <button
      type="button"
      class="format-button"
      class:open={openPopover === "link"}
      class:active={activeSet.has("link")}
      aria-label="Insert Link"
      aria-haspopup="dialog"
      aria-expanded={openPopover === "link"}
      use:tooltip={{ title: "Insert Link", markdown: "[text](url) · [[note]]", commandId: "link" }}
      bind:this={linkButton}
      onmousedown={keepFocus}
      onclick={() => togglePopover("link")}
    >
      <Link size={15} strokeWidth={1.9} />
    </button>
    {#if showClearFormat}
      <button
        type="button"
        class="format-button"
        aria-label="Clear Formatting"
        use:tooltip={{ title: "Clear Formatting", markdown: "Strip markdown marks", commandId: "clearFormatting" }}
        onmousedown={keepFocus}
        onclick={() => { hideTooltip(); runCommand("clearFormatting"); }}
      >
        <RemoveFormatting size={15} strokeWidth={1.9} />
      </button>
    {/if}
  </div>

  <div class="separator"></div>

  <!-- Lists & Quote -->
  <div class="group">
    {#each listCore as button (button.id)}{@render formatBtn(button)}{/each}
    {#if showQuote}
      {@render formatBtn({ id: "quote", title: "Quote", markdown: "> quote", icon: TextQuote })}
    {/if}
  </div>

  <div class="separator"></div>

  <!-- Blocks & Rich Insert -->
  <div class="group">
    {#if showCodeCallout}
      <button
        type="button"
        class="format-button"
        class:open={openPopover === "code"}
        class:active={activeSet.has("codeBlock")}
        aria-label="Code Block"
        aria-haspopup="dialog"
        aria-expanded={openPopover === "code"}
        use:tooltip={{ title: "Code Block", markdown: "```lang … ```", commandId: "codeBlock" }}
        bind:this={codeButton}
        onmousedown={keepFocus}
        onclick={() => togglePopover("code")}
      >
        <Braces size={15} strokeWidth={1.9} />
      </button>
      <button
        type="button"
        class="format-button"
        class:open={openPopover === "callout"}
        class:active={activeSet.has("callout")}
        aria-label="Callout"
        aria-haspopup="dialog"
        aria-expanded={openPopover === "callout"}
        use:tooltip={{ title: "Callout", markdown: "> [!note] Title", commandId: "callout" }}
        bind:this={calloutButton}
        onmousedown={keepFocus}
        onclick={() => togglePopover("callout")}
      >
        <MessageSquareWarning size={15} strokeWidth={1.9} />
      </button>
    {/if}
    <button
      type="button"
      class="format-button"
      class:open={openPopover === "table"}
      class:active={inTable}
      aria-label="Insert Table"
      aria-haspopup="dialog"
      aria-expanded={openPopover === "table"}
      use:tooltip={{ title: "Insert Table", markdown: "| Col 1 | Col 2 |", commandId: "table" }}
      bind:this={tableButton}
      onmousedown={keepFocus}
      onclick={() => togglePopover("table")}
    >
      <Table size={15} strokeWidth={1.9} />
    </button>
    {#if showDivider}
      {@render formatBtn({ id: "divider", title: "Divider", markdown: "---", icon: Minus })}
    {/if}
    <button
      type="button"
      class="format-button pill-btn insert-pill"
      class:open={openPopover === "insert"}
      aria-label="Insert Block"
      aria-haspopup="menu"
      aria-expanded={openPopover === "insert"}
      use:tooltip={{ title: "Insert Block", markdown: "Math, Mermaid, Date, Cover…" }}
      bind:this={insertButton}
      onmousedown={keepFocus}
      onclick={() => togglePopover("insert")}
    >
      <Plus size={14} strokeWidth={2.2} />
      <ChevronDown size={10} strokeWidth={2.2} />
    </button>
    {#if hasOverflow}
      <button
        type="button"
        class="format-button overflow-btn"
        class:open={moreOpen}
        class:has-active={overflowHasActive}
        aria-label="More formatting"
        aria-haspopup="menu"
        aria-expanded={moreOpen}
        use:tooltip={{ title: "More formatting", markdown: overflowHasActive ? "Active format inside" : undefined }}
        data-menu-trigger
        bind:this={moreButton}
        onmousedown={keepFocus}
        onclick={openMoreMenu}
      >
        <Ellipsis size={15} strokeWidth={1.9} />
      </button>
    {/if}
  </div>

  <!-- Context-aware Table Controls -->
  {#if inTable}
    <div class="context-pill" role="group" aria-label="Table tools">
      <span class="context-tag">Table</span>
      <button type="button" class="ctx-btn" aria-label="Insert Row Below" use:tooltip={{ title: "Insert Row Below", commandId: "tableInsertRowBelow" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableInsertRowBelow"); }}>
        <BetweenHorizontalEnd size={14} strokeWidth={1.9} />
      </button>
      <button type="button" class="ctx-btn" aria-label="Insert Column Right" use:tooltip={{ title: "Insert Column Right", commandId: "tableInsertColumnRight" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableInsertColumnRight"); }}>
        <BetweenVerticalEnd size={14} strokeWidth={1.9} />
      </button>
      <span class="ctx-sep"></span>
      <button type="button" class="ctx-btn" class:active={activeSet.has("tableAlignLeft")} aria-label="Align Left" use:tooltip={{ title: "Align Column Left", markdown: ":---", commandId: "tableAlignLeft" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableAlignLeft"); }}>
        <TextAlignStart size={13} strokeWidth={2} />
      </button>
      <button type="button" class="ctx-btn" class:active={activeSet.has("tableAlignCenter")} aria-label="Align Center" use:tooltip={{ title: "Align Column Center", markdown: ":---:", commandId: "tableAlignCenter" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableAlignCenter"); }}>
        <TextAlignCenter size={13} strokeWidth={2} />
      </button>
      <button type="button" class="ctx-btn" class:active={activeSet.has("tableAlignRight")} aria-label="Align Right" use:tooltip={{ title: "Align Column Right", markdown: "---:", commandId: "tableAlignRight" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableAlignRight"); }}>
        <TextAlignEnd size={13} strokeWidth={2} />
      </button>
      <span class="ctx-sep"></span>
      <button type="button" class="ctx-btn danger" aria-label="Delete Row" use:tooltip={{ title: "Delete Row", commandId: "tableDeleteRow" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("tableDeleteRow"); }}>
        <Trash size={13} strokeWidth={1.9} />
      </button>
    </div>
  {:else if inList}
    <div class="context-pill" role="group" aria-label="List tools">
      <button type="button" class="ctx-btn" aria-label="Outdent Item" use:tooltip={{ title: "Outdent Item", shortcut: "Shift+Tab" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("outdentList"); }}>
        <ListIndentDecrease size={14} strokeWidth={1.9} />
      </button>
      <button type="button" class="ctx-btn" aria-label="Indent Item" use:tooltip={{ title: "Indent Item", shortcut: "Tab" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("indentList"); }}>
        <ListIndentIncrease size={14} strokeWidth={1.9} />
      </button>
      {#if inTask}
        <span class="ctx-sep"></span>
        <button type="button" class="ctx-btn" aria-label="Move Done Tasks Down" use:tooltip={{ title: "Move Done Tasks Down", markdown: "Sort checked items to bottom", commandId: "moveDoneTasksDown" }} onmousedown={keepFocus} onclick={() => { hideTooltip(); runCommand("moveDoneTasksDown"); }}>
          <ArrowDownWideNarrow size={14} strokeWidth={1.9} />
        </button>
      {/if}
    </div>
  {/if}

  <div class="spacer"></div>

  <!-- Right utility group -->
  <div class="group">
    {#if showTidy}
      <button
        type="button"
        class="format-button"
        aria-label="Tidy Note"
        use:tooltip={{ title: "Tidy Note", markdown: "Normalize headings, lists & tables", commandId: "tidyNote" }}
        onmousedown={keepFocus}
        onclick={() => { hideTooltip(); runCommand("tidyNote"); }}
      >
        <Sparkles size={14} strokeWidth={1.9} />
      </button>
    {/if}
    <button
      type="button"
      class="format-button"
      class:open={openPopover === "help"}
      aria-label="Markdown Help"
      aria-haspopup="dialog"
      aria-expanded={openPopover === "help"}
      use:tooltip={{ title: "Markdown Cheat Sheet", markdown: "Syntax & shortcuts reference" }}
      bind:this={helpButton}
      onmousedown={keepFocus}
      onclick={() => togglePopover("help")}
    >
      <CircleQuestionMark size={15} strokeWidth={1.9} />
    </button>
  </div>
</div>

<!-- Styled keycap tooltip -->
{#if tip}
  <div class="keycap-tip align-{tip.align}" role="tooltip" style:left="{tip.x}px" style:top="{tip.y}px">
    <div class="tip-top">
      <span class="tip-title">{tip.title}</span>
      {#if tip.keys.length}
        <span class="tip-keys">
          {#each tip.keys as k, i (i)}<kbd>{k}</kbd>{/each}
        </span>
      {/if}
    </div>
    {#if tip.markdown}
      <div class="tip-md">{tip.markdown}</div>
    {/if}
  </div>
{/if}

<!-- Rich Popovers -->
{#if openPopover === "heading"}
  <Popover anchor={headingButton} label="Text style" onclose={closePopovers}>
    <HeadingPicker activeLevel={activeHeadingLevel} onpick={pickHeading} />
  </Popover>
{:else if openPopover === "link"}
  <Popover anchor={linkButton} label="Insert link" onclose={closePopovers}>
    <LinkPicker initialLabel={linkInitialLabel} onweblink={pickWebLink} onwikilink={pickWikilink} />
  </Popover>
{:else if openPopover === "code"}
  <Popover anchor={codeButton} label="Insert code block" onclose={closePopovers}>
    <CodeLangPicker onpick={pickCodeLanguage} />
  </Popover>
{:else if openPopover === "callout"}
  <Popover anchor={calloutButton} label="Insert callout" onclose={closePopovers}>
    <CalloutPicker onpick={pickCallout} />
  </Popover>
{:else if openPopover === "table"}
  <Popover anchor={tableButton} label="Insert table" onclose={closePopovers}>
    <TableSizePicker onpick={insertTable} />
  </Popover>
{:else if openPopover === "insert"}
  <Popover anchor={insertButton} label="Insert block" onclose={closePopovers}>
    <InsertBlockPicker onblock={pickBlock} ontemplate={pickTemplate} onattach={pickAttachment} />
  </Popover>
{:else if openPopover === "help"}
  <Popover anchor={helpButton} align="end" label="Markdown cheat sheet" onclose={closePopovers}>
    <CheatSheet />
  </Popover>
{/if}

<style>
  .formatting-bar {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 38px;
    flex: none;
    padding: 0 10px;
    border-bottom: 1px solid var(--ui-border);
    background: var(--ui-editor);
    overflow: hidden;
  }
  .formatting-bar.compact {
    height: 34px;
  }
  .group {
    display: flex;
    align-items: center;
    flex: none;
    gap: 1px;
  }
  .separator {
    flex: none;
    width: 1px;
    height: 16px;
    margin: 0 6px;
    background: var(--ui-border);
  }
  .spacer {
    flex: 1;
    min-width: 6px;
  }
  .format-button {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--ui-text-2);
    cursor: pointer;
    transition: background-color 0.1s ease, color 0.1s ease;
  }
  .format-button:hover,
  .format-button.open {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .format-button:focus-visible {
    outline: 2px solid rgba(var(--ui-accent-rgb), 0.7);
    outline-offset: -1px;
  }
  .format-button.active {
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-accent);
  }
  .format-button:active {
    background: color-mix(in srgb, var(--ui-chip) 70%, var(--ui-strong-border));
  }
  .pill-btn {
    width: auto;
    gap: 3px;
    padding: 0 7px;
  }
  .heading-pill {
    min-width: 42px;
    justify-content: space-between;
  }
  .heading-label {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: -0.02em;
    font-variant-numeric: tabular-nums;
  }
  .insert-pill {
    padding: 0 6px;
  }
  .overflow-btn.has-active::after {
    content: "";
    position: absolute;
    top: 4px;
    right: 4px;
    width: 5px;
    height: 5px;
    border-radius: 99px;
    background: var(--ui-accent);
  }

  /* Contextual Table / List Pill */
  .context-pill {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    flex: none;
    margin-left: 8px;
    padding: 2px 4px;
    border: 1px solid rgba(var(--ui-accent-rgb), 0.25);
    border-radius: 7px;
    background: rgba(var(--ui-accent-rgb), 0.08);
    animation: ctx-in 0.12s ease-out;
  }
  @keyframes ctx-in {
    from { opacity: 0; transform: translateX(-4px); }
    to { opacity: 1; transform: translateX(0); }
  }
  .context-tag {
    padding: 0 5px 0 3px;
    color: var(--ui-accent);
    font-size: 10.5px;
    font-weight: 650;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    user-select: none;
  }
  .ctx-sep {
    width: 1px;
    height: 13px;
    margin: 0 3px;
    background: rgba(var(--ui-accent-rgb), 0.22);
  }
  .ctx-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-2);
    cursor: pointer;
    transition: background-color 0.08s ease, color 0.08s ease;
  }
  .ctx-btn:hover {
    background: rgba(var(--ui-accent-rgb), 0.16);
    color: var(--ui-text);
  }
  .ctx-btn.active {
    background: rgba(var(--ui-accent-rgb), 0.24);
    color: var(--ui-accent);
  }
  .ctx-btn.danger:hover {
    background: rgba(239, 68, 68, 0.16);
    color: var(--ui-danger, #f87171);
  }

  /* Floating keycap tooltip */
  .keycap-tip {
    position: fixed;
    z-index: 950;
    pointer-events: none;
    padding: 6px 9px;
    border: 1px solid var(--ui-strong-border);
    border-radius: 8px;
    background: var(--ui-overlay-translucent, var(--ui-overlay));
    backdrop-filter: blur(14px);
    box-shadow: var(--ui-shadow);
    color: var(--ui-text);
    white-space: nowrap;
    animation: tip-in 0.09s ease-out;
  }
  .keycap-tip.align-center {
    transform: translateX(-50%);
  }
  .keycap-tip.align-end {
    transform: translateX(-100%);
  }
  @keyframes tip-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  .tip-top {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tip-title {
    font-size: 12px;
    font-weight: 600;
  }
  .tip-keys {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .tip-keys kbd {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    border: 1px solid var(--ui-strong-border);
    border-radius: 4px;
    background: var(--ui-chip);
    color: var(--ui-text-2);
    font-family: inherit;
    font-size: 10px;
    font-weight: 600;
    line-height: 1;
  }
  .tip-md {
    margin-top: 2px;
    color: var(--ui-text-3);
    font-family: var(--hc-mono-font, ui-monospace, monospace);
    font-size: 10.5px;
  }
</style>
