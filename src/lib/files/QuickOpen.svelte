<script lang="ts">
  import FileIcon from "./FileIcon.svelte";
  import { quickOpen } from "./logic";

  let {
    paths,
    letters,
    onPick,
    onClose,
  }: { paths: string[]; letters: Map<string, string>; onPick(path: string): void; onClose(): void } = $props();

  let query = $state("");
  let index = $state(0);
  const hits = $derived(quickOpen(paths, query));

  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = hits.length;
      if (n) index = (index + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (hits[index]) onPick(hits[index]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  }
  const split = (p: string) => {
    const i = p.lastIndexOf("/");
    return { name: p.slice(i + 1), dir: i < 0 ? "" : p.slice(0, i) };
  };
</script>

<div class="scrim" role="presentation" onclick={onClose}></div>
<div class="qo" role="dialog" aria-label="Go to file">
  <!-- svelte-ignore a11y_autofocus -->
  <input
    autofocus
    placeholder="Go to file"
    bind:value={query}
    oninput={() => (index = 0)}
    onkeydown={key}
  />
  {#each hits as p, i (p)}
    {@const s = split(p)}
    {@const letter = letters.get(p)}
    <div class="it" class:on={i === index} role="option" tabindex="-1" aria-selected={i === index} onclick={() => onPick(p)} onkeydown={() => {}}>
      <FileIcon name={s.name} />
      <span>{s.name}</span>
      <span class="p">{s.dir}{#if letter} · <span class="st {letter}">{letter}</span>{/if}</span>
    </div>
  {/each}
</div>

<style>
  .scrim { position: absolute; inset: 0; z-index: 19; }
  .qo { position: absolute; left: 50%; top: 56px; transform: translateX(-50%); width: min(480px, 90%); max-height: 60%; overflow: auto; background: var(--card); border: 1px solid var(--border-strong); border-radius: 10px; box-shadow: var(--shadow); z-index: 20; }
  input { width: 100%; border: 0; border-bottom: 1px solid var(--border); background: none; color: var(--text); font: inherit; font-size: 14px; padding: 10px 12px; outline: none; }
  .it { padding: 6px 12px; display: flex; gap: 8px; align-items: center; font-size: 12.5px; cursor: default; }
  .it.on { background: var(--selected); }
  .p { color: var(--muted); font-size: 12px; }
</style>
