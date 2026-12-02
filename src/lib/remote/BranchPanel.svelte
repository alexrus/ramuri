<script lang="ts">
  import { untrack } from "svelte";
  import { errText } from "../merge/conflict";
  import BranchView from "../branch-view/BranchView.svelte";
  import { clearGithubInterest, getOperationInfo, getRemoteNames, setGithubInterest } from "../ipc";
  import ConflictBanner from "../merge/ConflictBanner.svelte";
  import ConflictDiff from "../merge/ConflictDiff.svelte";
  import MergeCommitArea from "../merge/MergeCommitArea.svelte";
  import OpenInEditor from "../merge/OpenInEditor.svelte";
  import RebaseContinueArea from "../merge/RebaseContinueArea.svelte";
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { branchView } from "../stores/branchView.svelte";
  import { branchGitHub, commitChecks, repoGitHubState } from "../stores/github.svelte";
  import { repoStates } from "../stores/repoStates.svelte";
  import { tree } from "../stores/tree.svelte";
  import { selection } from "../stores/selection.svelte";
  import { onSnapshotsChanged, snapshots } from "../stores/snapshots.svelte";
  import { ghRepoId } from "../stores/worktrees";
  import { ciShas } from "../tree/logic";
  import { remoteButtons } from "./availability";
  import CommitCheckDot from "./CommitCheckDot.svelte";
  import FetchBanner from "./FetchBanner.svelte";
  import OpErrorLine from "./OpErrorLine.svelte";
  import PrButton from "./PrButton.svelte";
  import PrSeparator from "./PrSeparator.svelte";
  import RemoteButtons from "./RemoteButtons.svelte";
  import { remoteOps } from "./remoteOps.svelte";

  let { repoId, name }: { repoId: RepoId; name: string } = $props();

  const data = $derived(snapshots.get(repoId)?.data ?? null);
  // A worktree's branch lives on the parent's GitHub repo.
  const ghId = $derived(ghRepoId(selection.repos, repoId));
  // The PR button reads the GitHub repo's snapshot (a worktree's parent shares its branches).
  const ghData = $derived(ghId === repoId ? data : (snapshots.get(ghId)?.data ?? null));
  const lastFetch = $derived(repoStates.get(repoId)?.lastFetch);
  let remotes = $state<string[]>([]);
  $effect(() => {
    const id = repoId;
    remotes = [];
    getRemoteNames(id)
      .then((r) => {
        if (id === repoId) remotes = r;
      })
      .catch(() => {
        if (id === repoId) remotes = [];
      });
  });
  const opKind = $derived(data?.operation?.kind ?? "none");
  // Bumps on every applied snapshot, so the info reloads even when the version read is not tracked.
  let tick = $state(0);
  $effect(() => onSnapshotsChanged(() => tick++));
  let loaded = $state<{ repoId: RepoId; info: OperationInfo } | null>(null);
  let opGen = 0;
  let infoError = $state<string | null>(null);
  let infoRepo: RepoId | null = null;
  function loadInfo() {
    const id = repoId;
    const mine = ++opGen;
    // Another repo: its error is not this one's (same repo keeps it until the reload lands).
    if (id !== infoRepo) {
      infoRepo = id;
      infoError = null;
    }
    if (opKind === "none") {
      loaded = null;
      infoError = null;
      return;
    }
    getOperationInfo(id)
      .then((i) => {
        if (mine !== opGen) return;
        loaded = { repoId: id, info: i };
        infoError = null;
      })
      // Keep the last good info (the derived `info` drops it if repo or kind changed).
      .catch((e) => {
        if (mine === opGen) infoError = errText(e);
      });
  }
  // While an operation runs, reload its info on every new snapshot (a rebase can stop again).
  $effect(() => {
    void repoId;
    void tick;
    void opKind;
    untrack(loadInfo);
  });
  const info = $derived(loaded && loaded.repoId === repoId && loaded.info.kind.kind === opKind ? loaded.info : null);
  const hasOverride = $derived(opKind === "merge" || opKind === "rebase");
  const pull = $derived(data ? remoteButtons(data, name, remotes).pull : null);
  const openPr = $derived.by(() => {
    const pr = branchGitHub(ghId, name)?.pr;
    return pr?.state.kind === "open" ? pr : null;
  });
  const ghOk = $derived(repoGitHubState(ghId) === "ok");
  // Only the loaded remote groups get check dots (Not pushed commits have no remote run).
  const remoteShas = $derived(
    (branchView.history?.groups ?? [])
      .filter((g) => g.kind === "notPulled" || g.kind === "pushed")
      .flatMap((g) => g.commits.map((c) => c.sha)),
  );
  // Tree: rendered window reported by the list; CI only for the visible pushed commits.
  let treeRange = $state({ start: 0, end: 0 });
  const treeShas = $derived(ciShas(tree.rows, treeRange.start, treeRange.end, tree.unpushed));
  function onRange(start: number, end: number) {
    if (start !== treeRange.start || end !== treeRange.end) treeRange = { start, end };
  }
  function prFor(branch: string): number | null {
    const pr = branchGitHub(ghId, branch)?.pr;
    return pr?.state.kind === "open" ? pr.number : null;
  }
  const wantInterest = $derived((branchView.tab === "history" || branchView.tab === "tree") && ghOk);
  // Owns the clear: runs on repo change, unmount, or when the interest is no longer wanted.
  // `set` replaces the previous interest, so no clear is needed between two sets (History <-> Tree).
  let sentKey = "";
  $effect(() => {
    if (!wantInterest) return;
    const id = ghId;
    return () => {
      sentKey = "";
      // Errors are ignored on purpose: no noise.
      void clearGithubInterest(id).catch(() => {});
    };
  });
  $effect(() => {
    if (!wantInterest) return;
    const history = branchView.tab === "history";
    // Wait for the data to load: nothing loaded is a branch switch in flight.
    const loaded = branchView.historyFor?.repoId === repoId && branchView.historyFor.name === name;
    if (history ? !loaded : tree.rows.length === 0) return;
    const shas = history ? remoteShas : treeShas;
    const key = `${branchView.tab}\n${ghId}\n${name}\n${shas.join(",")}`;
    if (key === sentKey) return;
    sentKey = key;
    void setGithubInterest(ghId, { history: { branch: name, shas }, repoDetails: false }).catch(() => {});
  });
</script>

<div class="panel">
  <FetchBanner {repoId} {lastFetch} />
  <OpErrorLine scope="panel" {repoId} branch={name} />
  <div class="view">
    <BranchView
      {repoId}
      {name}
      commitAreaOverride={hasOverride ? commitArea : undefined}
      {commitCheck}
      {prFor}
      {onRange}
      prSeparator={openPr ? prSeparator : undefined}
    >
      {#snippet headerActions()}
        {#if data}<RemoteButtons {repoId} branch={name} {data} {remotes} />{/if}
        {#if ghData}<PrButton {ghId} branch={name} data={ghData} />{/if}
      {/snippet}
      {#snippet changesBanner()}
        {#if info}<ConflictBanner {repoId} {info} active={name} />{/if}
        {#if infoError && opKind !== "none"}
          <div class="info-err" role="alert">
            <span>Couldn't read the {opKind === "cherryPick" ? "cherry-pick" : opKind} state: {infoError}</span>
            <button class="btn sm" onclick={loadInfo}>Retry</button>
          </div>
        {/if}
      {/snippet}
      {#snippet conflictRowActions(file)}
        <OpenInEditor {repoId} path={file.path} />
      {/snippet}
      {#snippet conflictDiff(file)}
        <ConflictDiff {repoId} {file} />
      {/snippet}
      {#snippet notPulledAction()}
        <button class="btn sm" disabled={pull?.disabled ?? true} title={pull?.tooltip ?? undefined} onclick={() => remoteOps.pull(repoId, name, "panel")}>Pull</button>
      {/snippet}
    </BranchView>
  </div>
</div>

{#snippet commitCheck(sha: string)}
  <!-- Grey (no state) unless the repo's GitHub state is ok, e.g. after sign-out. -->
  <CommitCheckDot state={ghOk ? commitChecks(ghId, sha) : undefined} />
{/snippet}

{#snippet prSeparator()}
  {#if openPr}<PrSeparator pr={openPr} />{/if}
{/snippet}

{#snippet commitArea()}
  {#if opKind === "merge"}
    <MergeCommitArea {repoId} {info} />
  {:else}
    <RebaseContinueArea {repoId} {info} />
  {/if}
{/snippet}

<style>
  .panel { display: flex; flex-direction: column; height: 100%; min-width: 0; }
  .view { flex: 1; min-height: 0; }
  .info-err { display: flex; align-items: center; gap: 8px; padding: 5px 10px; font-size: 11.5px; color: var(--red); border-bottom: 1px solid var(--border); }
  .info-err span { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .btn { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
