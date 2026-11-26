<script module lang="ts">
  import { homeDir } from "@tauri-apps/api/path";

  // Read once per window: the home folder does not change while the app runs.
  let homePromise: Promise<string | null> | null = null;
  function loadHome(): Promise<string | null> {
    homePromise ??= homeDir().catch((e) => {
      console.error("homeDir failed", e);
      return null;
    });
    return homePromise;
  }
</script>

<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { openGithubUrl, revealRepo } from "../ipc";
  import { remoteOps } from "../remote/remoteOps.svelte";
  import { jobs } from "../stores/jobs.svelte";
  import { repoStates } from "../stores/repoStates.svelte";
  import { selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { tildePath } from "../terminals/header";
  import { fetchedLabel, githubRemoteUrl } from "./logic";
  import { repoDetails } from "./store.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const repo = $derived(selection.repos.find((r) => r.id === repoId));
  const lastFetch = $derived(repoStates.get(repoId)?.lastFetch);
  const unreadable = $derived.by(() => {
    const s = snapshots.get(repoId)?.status;
    return s?.kind === "error" && s.errorKind === "unreadable";
  });
  const fetching = $derived(!!jobs.running(repoId, "fetch"));
  const ghUrl = $derived(githubRemoteUrl(repoDetails.state.stats?.remotes));

  let home = $state<string | null>(null);
  $effect(() => {
    void loadHome().then((h) => (home = h));
  });

  // Plan's call: a 60 s ticker keeps "Fetched N min ago" fresh.
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });
</script>

<div class="main-h">
  <svg class="i ico" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M11 21.73a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73z" />
    <path d="M12 22V12" />
    <path d="m3.3 7 8.7 5 8.7-5" />
  </svg>
  <div class="repo-h">
    <b>{repo?.name ?? ""}</b>
    <span class="path">{repo ? tildePath(repo.root, home) : ""}</span>
  </div>
  <div class="spacer"></div>
  <span class="muted">{fetchedLabel(lastFetch, now)}</span>
  <button
    class="btn"
    disabled={fetching || unreadable}
    title={unreadable ? "Repository can't be read" : undefined}
    onclick={() => remoteOps.fetch(repoId, "panel")}
  >
    {#if fetching}<span class="spin"></span>{/if}Fetch
  </button>
  <button class="btn" title="Reveal in Finder" onclick={() => void revealRepo(repoId).catch((e) => console.error("revealRepo failed", e))}>Reveal in Finder</button>
  {#if ghUrl}
    {@const url = ghUrl}
    <button class="btn" title={url} onclick={() => void openGithubUrl(url).catch((e) => console.error("openGithubUrl failed", e))}>View on GitHub</button>
  {/if}
</div>

<style>
  .main-h { height: 52px; flex: none; display: flex; align-items: center; gap: 10px; padding: 0 16px; border-bottom: 1px solid var(--border); }
  .ico { width: 18px; height: 18px; color: var(--muted); fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; flex: none; }
  .repo-h { display: flex; flex-direction: column; justify-content: center; min-width: 0; }
  .repo-h b { font-size: 15px; }
  .path { font-size: 11.5px; color: var(--muted); font-family: ui-monospace, Menlo, monospace; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .spacer { flex: 1; }
  .muted { color: var(--muted); font-size: 12px; white-space: nowrap; }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; display: inline-flex; align-items: center; gap: 5px; white-space: nowrap; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.45; cursor: default; }
  .spin { width: 10px; height: 10px; border: 2px solid currentColor; border-right-color: transparent; border-radius: 50%; animation: spin 1s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
</style>
