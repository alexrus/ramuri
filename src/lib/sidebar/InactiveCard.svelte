<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import type { RepoId } from "../generated/RepoId";
  import { dragReorder } from "./dragReorder";

  let {
    repos,
    collapsed,
    onToggle,
    onActivate,
    onSelect,
    onDrop,
  }: {
    repos: RepoInfo[];
    collapsed: boolean;
    onToggle: () => void;
    onActivate: (id: RepoId) => void;
    onSelect: (id: RepoId) => void;
    onDrop: (moved: RepoId, k: number) => void;
  } = $props();
</script>

<div class="card inactive">
  <button class="card-h" aria-expanded={!collapsed} onclick={onToggle}>
    <span class="chev" class:open={!collapsed}>&#9656;</span>
    <span class="ttl">Inactive repositories</span>
    <span class="meta">{repos.length}</span>
  </button>
  {#if !collapsed}
    <div class="rows" use:dragReorder={{ ids: () => repos.map((r) => r.id), onDrop }}>
      {#each repos as r (r.id)}
        <div class="row" data-repo-id={r.id}>
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
            ><path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z" /><path d="M12 22V12" /><path d="m3.3 7 7.7 4.7a2 2 0 0 0 2 0L20.7 7" /></svg
          >
          <button class="lbl" onclick={() => onSelect(r.id)}>{r.name}</button>
          <button class="btn sm" data-no-drag onclick={() => onActivate(r.id)}>
            <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14" /><path d="M12 5v14" /></svg
            >Activate
          </button>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .card {
    overflow: hidden;
  }
  .card-h {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 4px 0 8px;
    cursor: pointer;
  }
  .chev {
    color: var(--faint);
    display: inline-block;
    transition: transform 0.1s;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .ttl {
    font-size: 11px;
    color: var(--faint);
    font-weight: 700;
    flex: 1;
  }
  .meta {
    color: var(--faint);
    font-size: 11px;
  }
  .rows {
    position: relative;
    margin-top: 4px;
  }
  :global(.sidebar[data-sidebar-style="blocks"]) .rows {
    background: var(--sidebar-block);
    border-radius: 10px;
    padding: 3px;
  }
  .i {
    width: 14px;
    height: 14px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
    color: var(--faint);
  }
  .btn .i {
    display: inline-block;
    vertical-align: -2px;
    margin-right: 4px;
  }
  .row {
    cursor: grab;
    -webkit-user-select: none;
    user-select: none;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
  }
  /* Activate shows on hover or keyboard focus, like the active repos' header actions. */
  .row .btn {
    visibility: hidden;
  }
  .row:hover .btn,
  .row:focus-within .btn {
    visibility: visible;
  }
  .lbl {
    all: unset;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    cursor: pointer;
  }
  .btn {
    font: inherit;
    font-size: 11.5px;
    padding: 2px 8px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn:hover {
    background: var(--sidebar-hover);
  }
</style>
