<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { openGithubUrl } from "../ipc";
  import { openSettings } from "../stores/selection.svelte";
  import { ago } from "../remote/errorText";
  import { githubAuth, githubStatuses, openPrs } from "../stores/github.svelte";
  import { emptyLine, failedLine, PR_STATUS_LABEL, PR_TABS, prBoxState, tabCounts, tabRows, type PrTab } from "./prs";

  let { repoId }: { repoId: RepoId } = $props();

  // The tab resets because the component is mounted fresh each time the panel opens.
  let tab = $state<PrTab>("review");
  const TAB_LABEL: Record<PrTab, string> = { review: "Review requested", mine: "Mine", all: "All" };

  const box = $derived(prBoxState(githubStatuses[repoId], githubAuth.value));
  const list = $derived(openPrs(repoId));
  const counts = $derived<Record<PrTab, number | null>>(list ? tabCounts(list) : { review: 0, mine: 0, all: 0 });
  const failed = $derived(list ? failedLine(list, tab) : null);
  const rows = $derived(list ? tabRows(list, tab) : []);
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });
</script>

<div class="box prs">
  <div class="box-h">
    Pull requests
    <span class="spacer"></span>
    {#if box.kind === "list"}
      <span class="seg">
        {#each PR_TABS as k (k)}
          <button class:on={tab === k} aria-pressed={tab === k} onclick={() => (tab = k)}>
            {TAB_LABEL[k]} · <b>{counts[k] ?? "–"}</b>
          </button>
        {/each}
      </span>
    {/if}
  </div>
  <div class="box-b">
    {#if box.kind === "signedOut"}
      <div class="empty">
        Sign in with gh to see pull requests ·
        <button class="link" onclick={() => openSettings("github")}>Open Settings</button>
      </div>
    {:else if box.kind === "noGitHub"}
      <div class="empty">Not a GitHub repository</div>
    {:else if box.kind === "unavailable"}
      <div class="empty">{box.text}</div>
    {:else}
      {#if list?.stale}<div class="note">Updated {ago(list.fetchedAt, now)}</div>{/if}
      {#if failed}
        <div class="empty">{failed}</div>
      {:else if rows.length === 0}
        <div class="empty">{emptyLine(tab)}</div>
      {:else}
        {#each rows as p (p.number)}
          <div
            class="pr"
            role="button"
            tabindex="0"
            title={`Open #${p.number} on GitHub`}
            onclick={() => openGithubUrl(p.url)}
            onkeydown={(e) => {
              if (e.key !== "Enter" && e.key !== " ") return;
              e.preventDefault();
              void openGithubUrl(p.url);
            }}
          >
            <span class="n mono">#{p.number}</span>
            <span class="t">{p.title}</span>
            <span class="who">{p.authorLogin}</span>
            <span class="br mono">{p.headRef} → {p.baseRef}</span>
            <span class="when">{ago(p.createdAt, now)}</span>
            <span class="prst st-{p.status.kind}">{PR_STATUS_LABEL[p.status.kind]}</span>
          </div>
        {/each}
      {/if}
      {#if list?.truncated}<div class="note">Showing the 100 most recently updated</div>{/if}
    {/if}
  </div>
</div>

<style>
  .box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; margin-bottom: 16px; }
  .box-h { display: flex; align-items: center; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .spacer { flex: 1; }
  .box-b { padding: 6px 8px; }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; text-transform: none; letter-spacing: 0; font-weight: 500; font-size: 12px; }
  .seg button { border: 0; background: transparent; color: var(--muted); padding: 3px 10px; font: inherit; cursor: pointer; }
  .seg button.on { background: var(--blue); color: #fff; }
  .seg button b { font-weight: 600; }
  .mono { font-family: ui-monospace, Menlo, monospace; }
  .pr { display: grid; grid-template-columns: 44px 1fr 90px 220px 70px 150px; gap: 10px; align-items: center; padding: 7px 6px; border-radius: 6px; cursor: pointer; }
  .pr:hover { background: var(--card-hover); }
  .pr + .pr { border-top: 1px solid var(--border); }
  .n { color: var(--muted); font-size: 12px; }
  .t { font-weight: 500; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .who, .when { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .br { color: var(--muted); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .prst { justify-self: start; font-size: 11px; padding: 1px 8px; border-radius: 10px; border: 1px solid currentColor; display: inline-flex; gap: 5px; align-items: center; white-space: nowrap; }
  .prst::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
  .st-readyToMerge { color: var(--green); }
  .st-ciFailed, .st-conflicts { color: var(--red); }
  .st-changesRequested, .st-ciRunning { color: var(--yellow); }
  .st-ciRunning::before { animation: pulse 1.4s ease-in-out infinite; }
  .st-draft, .st-awaitingReview { color: var(--muted); }
  @keyframes pulse { 50% { opacity: 0.35; } }
  .empty { padding: 14px 8px; color: var(--muted); }
  .note { padding: 4px 8px; font-size: 11.5px; color: var(--muted); }
  .link { font: inherit; border: 0; background: none; padding: 0; color: var(--blue); cursor: pointer; }
</style>
