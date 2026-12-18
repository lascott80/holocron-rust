<!-- Searchable language picker for fenced code blocks + Holocron special blocks. -->
<script lang="ts">
  let { onpick }: { onpick: (language: string) => void } = $props();

  let query = $state("");

  const LANGUAGES = [
    { id: "", label: "Plain text" },
    { id: "ts", label: "TypeScript" },
    { id: "js", label: "JavaScript" },
    { id: "python", label: "Python" },
    { id: "bash", label: "Bash / Shell" },
    { id: "powershell", label: "PowerShell" },
    { id: "sql", label: "SQL" },
    { id: "json", label: "JSON" },
    { id: "yaml", label: "YAML" },
    { id: "html", label: "HTML" },
    { id: "css", label: "CSS" },
    { id: "markdown", label: "Markdown" },
    { id: "rust", label: "Rust" },
    { id: "go", label: "Go" },
    { id: "csharp", label: "C#" },
    { id: "java", label: "Java" },
    { id: "cpp", label: "C++" },
    { id: "diff", label: "Diff" },
  ];

  const SPECIAL = [
    { id: "mermaid", label: "Mermaid" },
    { id: "query", label: "Query" },
    { id: "base", label: "Base" },
  ];

  const trimmed = $derived(query.trim().toLowerCase());
  const filteredLangs = $derived(
    trimmed
      ? LANGUAGES.filter((l) => l.id.includes(trimmed) || l.label.toLowerCase().includes(trimmed))
      : LANGUAGES,
  );
  const filteredSpecial = $derived(
    trimmed
      ? SPECIAL.filter((l) => l.id.includes(trimmed) || l.label.toLowerCase().includes(trimmed))
      : SPECIAL,
  );

  function onSubmit(event: SubmitEvent) {
    event.preventDefault();
    const first = filteredLangs[0] ?? filteredSpecial[0];
    onpick(first ? first.id : query.trim());
  }
</script>

<div class="code-picker">
  <form onsubmit={onSubmit}>
    <input
      class="search"
      type="text"
      bind:value={query}
      placeholder="Language (e.g. ts, python)…"
      aria-label="Filter code block language"
      data-autofocus
    />
  </form>
  {#if filteredLangs.length}
    <div class="section-label">Languages</div>
    <div class="pills">
      {#each filteredLangs as lang (lang.id || "plain")}
        <button
          type="button"
          class="pill"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => onpick(lang.id)}
        >
          <span>{lang.label}</span>
          {#if lang.id}<span class="tag">{lang.id}</span>{/if}
        </button>
      {/each}
    </div>
  {/if}
  {#if filteredSpecial.length}
    <div class="section-label">Holocron Blocks</div>
    <div class="pills special">
      {#each filteredSpecial as blk (blk.id)}
        <button
          type="button"
          class="pill accent"
          onmousedown={(e) => e.preventDefault()}
          onclick={() => onpick(blk.id)}
        >
          <span>{blk.label}</span>
          <span class="tag">```{blk.id}</span>
        </button>
      {/each}
    </div>
  {/if}
  {#if !filteredLangs.length && !filteredSpecial.length && trimmed}
    <button
      type="button"
      class="custom-btn"
      onmousedown={(e) => e.preventDefault()}
      onclick={() => onpick(query.trim())}
    >
      Insert <code>```{query.trim()}</code>
    </button>
  {/if}
</div>

<style>
  .code-picker {
    width: 268px;
    padding: 8px;
  }
  .search {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 9px;
    border: 1px solid var(--ui-border);
    border-radius: 6px;
    background: var(--ui-field, var(--ui-chip));
    color: var(--ui-text);
    font-size: 12.5px;
    outline: none;
  }
  .search:focus {
    border-color: var(--ui-accent);
  }
  .section-label {
    margin: 8px 2px 4px;
    color: var(--ui-text-3);
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .pills {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 3px;
    max-height: 186px;
    overflow-y: auto;
  }
  .pills.special {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  .pill {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    padding: 5px 7px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: transparent;
    color: var(--ui-text);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    transition: background-color 0.08s ease;
  }
  .pill:hover,
  .pill:focus-visible {
    background: var(--ui-chip);
    border-color: var(--ui-border);
    outline: none;
  }
  .pill.accent {
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    background: rgba(var(--ui-accent-rgb), 0.08);
    border-color: rgba(var(--ui-accent-rgb), 0.2);
  }
  .pill.accent:hover {
    background: rgba(var(--ui-accent-rgb), 0.16);
  }
  .tag {
    color: var(--ui-text-3);
    font-family: var(--hc-mono-font, ui-monospace, monospace);
    font-size: 10.5px;
  }
  .custom-btn {
    width: 100%;
    margin-top: 8px;
    padding: 7px 10px;
    border: 1px solid var(--ui-border);
    border-radius: 6px;
    background: var(--ui-chip);
    color: var(--ui-text);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
  }
  .custom-btn:hover {
    border-color: var(--ui-accent);
  }
</style>
