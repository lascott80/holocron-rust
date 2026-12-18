<!-- Markdown rendered read-only inside a canvas card (UI-45): the rich-copy
     renderer's HTML, sanitised as notes' HTML is (ED-55), with its inline
     e-mail styles dropped so the card follows the theme. Web links open in
     the browser through main's safe open; wikilinks open the note. -->
<script module lang="ts">
  type Renderers = {
    markdownToHtml: (markdown: string, options?: Record<string, unknown>) => string;
    sanitizeHtml: (html: string) => DocumentFragment;
  };
  let renderers: Promise<Renderers> | null = null;

  /** The editor's renderer and sanitiser, loaded once for every card (they share the editor's bundle). */
  function loadRenderers(): Promise<Renderers> {
    renderers ??= Promise.all([import("@editor/markdownToHtml.js"), import("@editor/html.js")]).then(([markdown, html]) => ({
      markdownToHtml: markdown.markdownToHtml as Renderers["markdownToHtml"],
      sanitizeHtml: html.sanitizeHtml as unknown as Renderers["sanitizeHtml"],
    }));
    return renderers;
  }
</script>

<script lang="ts">
  import { host, run } from "../../lib/host";

  let { markdown }: { markdown: string } = $props();

  let container = $state<HTMLDivElement>();

  $effect(() => {
    const text = markdown;
    const target = container;
    if (!target) return;
    let cancelled = false;
    void loadRenderers().then(({ markdownToHtml, sanitizeHtml }) => {
      if (cancelled) return;
      // Raw HTML passes through here and is cleaned with everything else below.
      const html = markdownToHtml(text, { sanitize: (raw: string) => raw });
      const fragment = sanitizeHtml(html);
      // Map markdownToHtml's email callout colours back to theme-aware classes before dropping inline styles.
      const CALLOUT_RGB: Record<string, string> = {
        "rgb(31, 111, 191)": "blue",
        "rgb(31, 157, 92)": "green",
        "rgb(118, 84, 214)": "purple",
        "rgb(196, 146, 0)": "yellow",
        "rgb(196, 47, 53)": "red",
        "rgb(107, 114, 128)": "gray",
      };
      for (const td of fragment.querySelectorAll<HTMLTableCellElement>("table > tbody > tr > td[style], table > tr > td[style]")) {
        const family = CALLOUT_RGB[td.style.borderLeftColor];
        const table = family ? td.closest("table") : null;
        if (family && table) {
          table.classList.add("canvas-callout", `canvas-callout-${family}`);
          const firstP = td.querySelector(":scope > p");
          if (firstP) firstP.classList.add("canvas-callout-title");
        }
      }
      for (const element of fragment.querySelectorAll("[style]")) element.removeAttribute("style");
      target.replaceChildren(fragment);
    });
    return () => {
      cancelled = true;
    };
  });

  function onClick(event: MouseEvent) {
    const element = event.target instanceof Element ? event.target : null;
    const url = element?.closest<HTMLElement>("[data-href]")?.dataset.href;
    if (url) {
      event.preventDefault();
      host.postEditor({ type: "openURL", url });
      return;
    }
    const target = element?.closest<HTMLElement>("[data-target]")?.dataset.target;
    if (target) {
      event.preventDefault();
      run("openLink", target, true);
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
<div class="markdown" bind:this={container} onclick={onClick}></div>

<style>
  .markdown {
    font-size: 13.5px;
    line-height: 1.5;
    color: var(--ui-body);
    overflow-wrap: anywhere;
    user-select: text;
    cursor: text;
  }
  .markdown :global(p),
  .markdown :global(ul),
  .markdown :global(ol),
  .markdown :global(pre),
  .markdown :global(blockquote),
  .markdown :global(table) {
    margin: 0 0 8px;
  }
  .markdown :global(> div > :last-child) {
    margin-bottom: 0;
  }
  .markdown :global(h1),
  .markdown :global(h2),
  .markdown :global(h3),
  .markdown :global(h4),
  .markdown :global(h5),
  .markdown :global(h6) {
    margin: 0 0 6px;
    line-height: 1.25;
    font-weight: 600;
    color: var(--hc-heading, var(--ui-strong));
  }
  .markdown :global(h1) {
    font-size: 1.45em;
  }
  .markdown :global(h2) {
    font-size: 1.25em;
  }
  .markdown :global(h3) {
    font-size: 1.1em;
  }
  .markdown :global(ul),
  .markdown :global(ol) {
    padding-left: 22px;
  }
  .markdown :global(code) {
    font-family: var(--hc-mono, ui-monospace, Consolas, monospace);
    font-size: 0.88em;
    padding: 1px 4px;
    border-radius: 4px;
    border: 1px solid var(--ui-border);
    background: var(--ui-code);
  }
  .markdown :global(pre) {
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid var(--ui-border);
    background: var(--ui-code);
    white-space: pre-wrap;
  }
  .markdown :global(pre code) {
    padding: 0;
    border: 0;
    background: none;
  }
  .markdown :global(blockquote) {
    padding: 2px 0 2px 10px;
    border-left: 3px solid var(--ui-strong-border);
    color: var(--hc-quote, var(--ui-text-2));
  }
  .markdown :global(a) {
    color: var(--ui-accent);
    text-decoration: none;
    cursor: pointer;
  }
  .markdown :global(a:hover) {
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .markdown :global(mark) {
    background: var(--hc-highlight, rgba(var(--hc-callout-yellow, 232, 193, 90), 0.35));
    border-radius: 3px;
    padding: 0 2px;
    color: inherit;
  }
  .markdown :global(img) {
    max-width: 100%;
    height: auto;
    border-radius: 4px;
  }
  .markdown :global(hr) {
    border: 0;
    border-top: 1px solid var(--ui-border);
    margin: 10px 0;
  }
  .markdown :global(table) {
    border-collapse: collapse;
  }
  .markdown :global(th),
  .markdown :global(td) {
    padding: 3px 8px;
    border: 1px solid var(--ui-border);
    vertical-align: top;
  }
  .markdown :global(th) {
    background: var(--ui-surface-subtle, var(--ui-raised));
    font-weight: 600;
  }
  .markdown :global(table.canvas-callout) {
    width: 100%;
    border-collapse: separate;
    border-spacing: 0;
    border-radius: 6px;
    overflow: hidden;
    margin: 0 0 8px;
    --cc-rgb: var(--hc-callout-blue, 90, 180, 255);
    --cc-text: var(--hc-callout-blue-text, 140, 203, 255);
  }
  .markdown :global(table.canvas-callout-green) { --cc-rgb: var(--hc-callout-green); --cc-text: var(--hc-callout-green-text); }
  .markdown :global(table.canvas-callout-purple) { --cc-rgb: var(--hc-callout-purple); --cc-text: var(--hc-callout-purple-text); }
  .markdown :global(table.canvas-callout-yellow) { --cc-rgb: var(--hc-callout-yellow); --cc-text: var(--hc-callout-yellow-text); }
  .markdown :global(table.canvas-callout-red) { --cc-rgb: var(--hc-callout-red); --cc-text: var(--hc-callout-red-text); }
  .markdown :global(table.canvas-callout-gray) { --cc-rgb: var(--hc-callout-gray); --cc-text: var(--hc-callout-gray-text); }
  .markdown :global(table.canvas-callout td) {
    padding: 8px 11px;
    border: 1px solid rgba(var(--cc-rgb), 0.25);
    border-left: 3px solid rgba(var(--cc-rgb), 0.85);
    border-radius: 6px;
    background: rgba(var(--cc-rgb), 0.1);
  }
  .markdown :global(table.canvas-callout .canvas-callout-title) {
    font-weight: 600;
    color: rgb(var(--cc-text));
    margin-bottom: 4px;
  }
  .markdown :global(table.canvas-callout td > :last-child) {
    margin-bottom: 0;
  }
  .markdown :global(input[type="checkbox"]) {
    margin: 0 6px 0 0;
    vertical-align: middle;
    pointer-events: none;
  }
</style>
