<script lang="ts">
  import { parseMarkdown, type Inline } from "./markdown";

  let { text }: { text: string } = $props();
  const blocks = $derived(parseMarkdown(text));
</script>

{#snippet spans(list: Inline[])}
  {#each list as s}
    {#if s.code && s.bold}<strong><code>{s.text}</code></strong>
    {:else if s.code}<code>{s.text}</code>
    {:else if s.bold}<strong>{s.text}</strong>
    {:else}{s.text}{/if}
  {/each}
{/snippet}

<div class="md">
  {#each blocks as b}
    {#if b.kind === "p"}
      <p>{@render spans(b.inline)}</p>
    {:else if b.kind === "h"}
      <h4>{@render spans(b.inline)}</h4>
    {:else if b.kind === "code"}
      <pre>{b.text}</pre>
    {:else if b.kind === "ul"}
      <ul>
        {#each b.items as item}<li>{@render spans(item)}</li>{/each}
      </ul>
    {:else}
      <ol start={b.start}>
        {#each b.items as item}<li>{@render spans(item)}</li>{/each}
      </ol>
    {/if}
  {/each}
</div>

<style>
  .md {
    font-size: 13px;
    line-height: 1.5;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  p,
  li {
    margin: 0;
    white-space: pre-line;
  }
  .md > * + * {
    margin-top: 8px;
  }
  h4 {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }
  ul,
  ol {
    margin: 0;
    padding-left: 20px;
  }
  li + li {
    margin-top: 3px;
  }
  code {
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 0.88em;
    background: var(--badge);
    padding: 1px 4px;
    border-radius: 4px;
  }
  pre {
    margin: 0;
    padding: 8px 10px;
    border-radius: 7px;
    background: var(--bg);
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 11.5px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
