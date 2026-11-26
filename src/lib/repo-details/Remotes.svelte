<script lang="ts">
  import { repoDetails } from "./store.svelte";

  const remotes = $derived(repoDetails.state.stats?.remotes ?? null);
</script>

<div class="box">
  <div class="box-h">Remotes{remotes ? ` · ${remotes.length}` : ""}</div>
  <div class="box-b">
    {#if remotes === null}
      <div class="empty"><span class="skeleton"></span></div>
    {:else if remotes.length === 0}
      <div class="empty">No remotes</div>
    {:else}
      {#each remotes as r (r.name)}
        <div class="rem">
          <svg class="i muted" viewBox="0 0 24 24" aria-hidden="true"><path d="M17.5 19H9a7 7 0 1 1 6.71-9h1.79a4.5 4.5 0 1 1 0 9Z" /></svg>
          <b>{r.name}</b>
          <span class="url" title={r.pushUrl ? `Push: ${r.pushUrl}` : undefined}>{r.fetchUrl ?? ""}</span>
          {#if r.githubUrl}<span class="pill">GitHub</span>{:else if r.host}<span class="pill">{r.host}</span>{:else}<span></span>{/if}
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; }
  .box-h { padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .box-b { padding: 6px 8px; }
  .i { width: 14px; height: 14px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .muted { color: var(--muted); }
  .rem { display: grid; grid-template-columns: 18px 90px 1fr auto; gap: 10px; align-items: center; padding: 8px 6px; border-radius: 6px; }
  .rem + .rem { border-top: 1px solid var(--border); }
  .url { font-family: ui-monospace, Menlo, monospace; font-size: 12px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pill { font-size: 11px; padding: 1px 7px; border-radius: 10px; border: 1px solid var(--border); color: var(--muted); white-space: nowrap; }
  .empty { padding: 10px 6px; color: var(--muted); }
  .skeleton { display: inline-block; width: 120px; height: 14px; border-radius: 4px; background: var(--badge); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.45; } }
</style>
