<script lang="ts">
  import type { LastFetch } from "../generated/LastFetch";
  import type { RepoId } from "../generated/RepoId";
  import Icon from "../ui/Icon.svelte";
  import { fetchBannerText } from "./errorText";
  import { remoteOps } from "./remoteOps.svelte";

  let { repoId, lastFetch }: { repoId: RepoId; lastFetch: LastFetch | null | undefined } = $props();

  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });
  let details = $state(false);

  const text = $derived(lastFetch ? fetchBannerText(lastFetch, now) : "");
  const head = $derived(text.split(" · ")[0]);
  const rest = $derived(text.slice(head.length));
  const show = $derived(!!lastFetch && !lastFetch.ok && !remoteOps.bannerDismissed(repoId, lastFetch.at));
</script>

{#if show && lastFetch}
  <div class="banner" role="status">
    <span class="txt"><b>{head}</b>{rest}. ↑↓ may be stale.</span>
    <span class="sp"></span>
    <button class="btn" onclick={() => remoteOps.fetch(repoId, "panel")}>Retry</button>
    <button class="btn" onclick={() => (details = !details)}>Details</button>
    <button class="x" aria-label="Dismiss" onclick={() => remoteOps.dismissBanner(repoId, lastFetch.at)}><Icon name="x" /></button>
  </div>
  {#if details && lastFetch.error}<pre class="selectable">{lastFetch.error.stderr}</pre>{/if}
{/if}

<style>
  .banner { display: flex; align-items: center; gap: 10px; padding: 8px 16px; border-bottom: 1px solid var(--border); font-size: 12.5px; background: var(--card); }
  .banner::before { content: "⚠"; color: var(--yellow); }
  .sp { flex: 1; }
  pre { margin: 0; padding: 6px 16px; border-bottom: 1px solid var(--border); white-space: pre-wrap; font-family: ui-monospace, monospace; font-size: 11.5px; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
  .x { font: inherit; font-size: 15px; line-height: 1; border: none; background: none; color: var(--muted); cursor: pointer; padding: 0 4px; display: inline-flex; align-items: center; }
</style>
