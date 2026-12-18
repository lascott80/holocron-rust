<!-- Compact interactive 1-hop local graph for the Inspector's Links tab:
     current note centred, incoming backlinks and outgoing links arranged
     around it. Click any neighbour to open it (Ctrl+click for a new tab). -->
<script lang="ts">
  import { Maximize2 } from "@lucide/svelte";
  import type { NoteDetails } from "@shared/ipc";
  import { stem } from "@core/paths";
  import { app } from "../../lib/app.svelte";
  import { run } from "../../lib/host";

  let { path, details }: { path: string; details: NoteDetails } = $props();

  interface Neighbour {
    key: string;
    label: string;
    target: string;
    isPath: boolean;
    resolved: boolean;
    direction: "in" | "out" | "both";
    x: number;
    y: number;
  }

  let hovered = $state<string | null>(null);

  const W = 230;
  const H = 166;
  const CX = W / 2;
  const CY = H / 2;

  const centerTitle = $derived(stem(path));

  const neighbours = $derived.by((): Neighbour[] => {
    const map = new Map<string, Omit<Neighbour, "x" | "y">>();
    for (const back of details.backlinks) {
      if (back.source === path) continue;
      map.set(back.source.toLowerCase(), {
        key: back.source,
        label: back.title,
        target: back.source,
        isPath: true,
        resolved: true,
        direction: "in",
      });
    }
    for (const out of details.outgoing) {
      const k = (out.resolved ?? out.target).toLowerCase();
      if (out.resolved === path) continue;
      const existing = map.get(k);
      if (existing) {
        existing.direction = "both";
      } else {
        map.set(k, {
          key: out.resolved ?? `missing:${out.target}`,
          label: out.resolved ? stem(out.resolved) : out.target,
          target: out.resolved ?? out.target,
          isPath: Boolean(out.resolved),
          resolved: Boolean(out.resolved),
          direction: "out",
        });
      }
    }
    const items = [...map.values()].slice(0, 14);
    const total = items.length;
    return items.map((item, i) => {
      const angle = (i / Math.max(total, 1)) * Math.PI * 2 - Math.PI / 2;
      const rx = total > 8 ? 86 : 74;
      const ry = total > 8 ? 58 : 52;
      return {
        ...item,
        x: CX + Math.cos(angle) * rx,
        y: CY + Math.sin(angle) * ry,
      };
    });
  });

  function openNode(event: MouseEvent, node: Neighbour) {
    const newTab = event.ctrlKey || event.metaKey || event.button === 1;
    if (node.isPath) run("open", node.target, newTab);
    else run("openLink", node.target, newTab);
  }

  function openFullLocalGraph() {
    app.graphScope = "local";
    app.graphOpen = true;
  }

  const short = (text: string) => (text.length > 14 ? text.slice(0, 13) + "…" : text);
</script>

{#if neighbours.length > 0}
  <section class="mini-graph-section">
    <div class="header">
      <span class="section-label">Local graph</span>
      <button class="expand-btn" title="Open full local graph" aria-label="Open full local graph" onclick={openFullLocalGraph}>
        <Maximize2 size={12} />
      </button>
    </div>
    <div class="stage">
      <svg viewBox="0 0 {W} {H}" role="img" aria-label="Local connections for {centerTitle}">
        {#each neighbours as node (node.key)}
          {@const lit = hovered === node.key}
          <line
            x1={CX}
            y1={CY}
            x2={node.x}
            y2={node.y}
            class="edge"
            class:lit
            class:dim={hovered !== null && !lit}
            class:dashed={!node.resolved}
          />
        {/each}

        {#each neighbours as node (node.key)}
          {@const lit = hovered === node.key}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <g
            class="node"
            class:lit
            class:dim={hovered !== null && !lit}
            class:missing={!node.resolved}
            class:both={node.direction === "both"}
            transform="translate({node.x}, {node.y})"
            onpointerenter={() => (hovered = node.key)}
            onpointerleave={() => hovered === node.key && (hovered = null)}
            onclick={(event) => openNode(event, node)}
          >
            <title>{node.label} ({node.direction === "in" ? "backlink" : node.direction === "both" ? "linked both ways" : node.resolved ? "outgoing link" : "not created yet"})</title>
            <circle r={lit ? 5.5 : 4.2} class="dot" />
            <text y={node.y < CY ? -8 : 13} text-anchor="middle" class="label">{short(node.label)}</text>
          </g>
        {/each}

        <g class="center" transform="translate({CX}, {CY})">
          <title>{centerTitle}</title>
          <circle r="11" class="glow" />
          <circle r="6" class="core" />
          <text y="18" text-anchor="middle" class="center-label">{short(centerTitle)}</text>
        </g>
      </svg>
    </div>
  </section>
{/if}

<style>
  .mini-graph-section {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .expand-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text-3);
    transition: background-color 0.1s, color 0.1s;
  }
  .expand-btn:hover {
    background: var(--ui-chip);
    color: var(--ui-text);
  }
  .stage {
    border: 1px solid var(--ui-border);
    border-radius: 8px;
    background: var(--ui-editor);
    overflow: hidden;
  }
  svg {
    display: block;
    width: 100%;
    height: 166px;
    user-select: none;
  }
  .edge {
    stroke: var(--ui-strong-border);
    stroke-width: 1.1;
    opacity: 0.65;
    transition: opacity 0.12s, stroke 0.12s;
  }
  .edge.dashed {
    stroke-dasharray: 3 3;
    opacity: 0.45;
  }
  .edge.lit {
    stroke: var(--ui-accent);
    stroke-width: 1.6;
    opacity: 1;
  }
  .edge.dim {
    opacity: 0.16;
  }
  .node {
    cursor: pointer;
    transition: opacity 0.12s;
  }
  .node.dim {
    opacity: 0.3;
  }
  .node .dot {
    fill: var(--ui-text-2);
    stroke: var(--ui-editor);
    stroke-width: 1.5;
    transition: fill 0.12s, r 0.12s;
  }
  .node.both .dot {
    fill: var(--ui-accent-text);
  }
  .node.missing .dot {
    fill: var(--ui-editor);
    stroke: var(--ui-faint);
    stroke-dasharray: 2 2;
  }
  .node.lit .dot {
    fill: var(--ui-accent);
  }
  .label {
    font-size: 9px;
    fill: var(--ui-text-3);
    pointer-events: none;
  }
  .node.lit .label {
    fill: var(--ui-text);
    font-weight: 600;
  }
  .center .glow {
    fill: rgba(var(--ui-accent-rgb), 0.18);
  }
  .center .core {
    fill: var(--ui-accent);
    stroke: var(--ui-editor);
    stroke-width: 1.8;
  }
  .center-label {
    font-size: 9.5px;
    font-weight: 600;
    fill: var(--ui-text);
    pointer-events: none;
  }
</style>
