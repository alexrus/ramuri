<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import type { RepoInfo } from "../generated/RepoInfo";
  import { snapshots } from "../stores/snapshots.svelte";

  let { source, sources, onPick }: { source: RepoId; sources: RepoInfo[]; onPick(id: RepoId): void } = $props();

  let open = $state(false);
  let el: HTMLDivElement;

  function branch(id: RepoId): string {
    const h = snapshots.get(id)?.data?.head;
    if (!h) return "…";
    return h.kind === "detached" ? h.sha.slice(0, 7) : h.name;
  }
  function pick(id: RepoId) {
    open = false;
    if (id !== source) onPick(id);
  }
</script>

<svelte:window onclick={(e) => open && !el.contains(e.target as Node) && (open = false)} />

<div class="picker" bind:this={el}>
  <button class="pill" aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>
    {branch(source)} <span class="caret">▾</span>
  </button>
  {#if open}
    <div class="menu" role="menu">
      {#snippet row(r: RepoInfo)}
        <button class="item" class:on={r.id === source} role="menuitem" onclick={() => pick(r.id)}>
          <span class="b">{branch(r.id)}</span>
          <span class="p">{r.root}</span>
        </button>
      {/snippet}
      <div class="sec">CURRENT BRANCH</div>
      {#if sources[0]}{@render row(sources[0])}{/if}
      {#if sources.length > 1}
        <div class="sec">WORKTREES</div>
        {#each sources.slice(1) as r (r.id)}{@render row(r)}{/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .picker { position: relative; }
  .pill { border: 1px solid var(--border); background: var(--card); color: var(--text); border-radius: 6px; padding: 3px 9px; font: inherit; font-size: 12px; cursor: pointer; display: inline-flex; gap: 6px; align-items: center; }
  .pill:hover { background: var(--card-hover); }
  .caret { color: var(--muted); font-size: 10px; }
  .menu { position: absolute; top: calc(100% + 4px); left: 0; z-index: 10; min-width: 280px; background: var(--card); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow); padding: 4px 0; }
  .sec { font-size: 11px; font-weight: 600; color: var(--muted); padding: 8px 12px 4px; letter-spacing: 0.03em; }
  .item { display: flex; flex-direction: column; align-items: flex-start; width: 100%; border: 0; background: none; color: var(--text); font: inherit; text-align: left; padding: 5px 12px; cursor: pointer; }
  .item:hover, .item.on { background: var(--selected); }
  .b { font-size: 12.5px; font-weight: 600; }
  .p { font-size: 11px; color: var(--muted); max-width: 360px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
