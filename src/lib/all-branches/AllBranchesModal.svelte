<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import { githubStatuses } from "../stores/github.svelte";
  import { closeAllBranches, selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { createAllBranchesData } from "./allBranches.svelte";
  import BranchTable, { type Item, type Sort, type SortKey } from "./BranchTable.svelte";
  import { buildRows, view } from "./rows";

  let { repoId }: { repoId: RepoId } = $props();

  // Filter, scope and sort live in component state: they reset on each open.
  let filter = $state("");
  let scope = $state<"all" | "local" | "remote">("all");
  let sort = $state<Sort>({ key: "lastCommit", dir: "desc" });
  let range = $state<[number, number]>([0, 0]);
  let input: HTMLInputElement | undefined = $state();

  const data = createAllBranchesData(untrack(() => repoId)); // one instance per open: the modal is mounted per repo
  const repoName = $derived(selection.repos.find((r) => r.id === repoId)?.name ?? "");
  const snap = $derived(snapshots.get(repoId));

  const rows = $derived(
    snap?.data ? buildRows(snap.data, githubStatuses[repoId] ?? null, data.remotePrs) : [],
  );
  const shown = $derived(view(rows, { filter, scope, sort, authors: data.authors }));
  const items = $derived<Item[]>(
    shown.groups.flatMap((g) => [
      { kind: "group" as const, group: g.group, count: g.rows.length },
      ...g.rows.map((r) => ({ kind: "row" as const, row: r.row, match: r.match })),
    ]),
  );

  const DEFAULT_DIR: Record<SortKey, "asc" | "desc"> = { name: "asc", lastCommit: "desc", author: "asc" };
  function toggleSort(key: SortKey) {
    sort =
      sort.key === key
        ? { key, dir: sort.dir === "asc" ? "desc" : "asc" }
        : { key, dir: DEFAULT_DIR[key] };
  }

  // Authors only for the rendered window; refreshed when the window or the list changes.
  $effect(() => {
    const [s, e] = range;
    const shas = items
      .slice(s, e)
      .flatMap((it) => (it.kind === "row" ? [it.row.tipSha] : []));
    untrack(() => data.loadAuthors(shas));
  });

  // A broken repo has nothing to list.
  $effect(() => {
    if (snap?.status.kind === "error") void closeAllBranches();
  });

  onMount(() => {
    input?.focus();
    return () => data.dispose();
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented) {
      e.preventDefault();
      void closeAllBranches();
    }
  }

  const SCOPES: ["all" | "local" | "remote", string][] = [
    ["all", "All"],
    ["local", "Local"],
    ["remote", "Remote only"],
  ];
</script>

<svelte:window onkeydown={onKey} />

<div class="scrim" role="presentation">
  <div class="modal" role="dialog" aria-modal="true" aria-label="All branches">
    <div class="modal-h">
      <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
        ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
      >
      <b>All branches</b><span class="muted">{repoName}</span>
      <label class="search">
        <input bind:this={input} bind:value={filter} placeholder="Filter branches" spellcheck="false" />
      </label>
      <span class="seg">
        {#each SCOPES as [key, label] (key)}
          <button class:on={scope === key} aria-pressed={scope === key} onclick={() => (scope = key)}>{label}</button>
        {/each}
      </span>
      <button class="icon-btn" aria-label="Close" title="Close (Esc)" onclick={() => void closeAllBranches()}>
        <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg>
      </button>
    </div>
    {#if shown.empty}
      <p class="none">No branches match <code>{filter}</code></p>
    {:else if rows.length === 0}
      <p class="none">No branches</p>
    {:else}
      <BranchTable {items} authors={data.authors} {sort} onSort={toggleSort} onRange={(s, e) => (range = [s, e])} />
    {/if}
    <div class="foot">
      <span>{shown.total} branches</span>
      <span>Double click = switch / checkout</span>
      <span>Right click = branch context menu</span>
    </div>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.28); display: flex; align-items: center; justify-content: center; z-index: 50; }
  .modal { width: 940px; height: 620px; max-width: calc(100vw - 32px); max-height: calc(100vh - 32px); background: var(--window); color: var(--text); border: 1px solid var(--border-strong); border-radius: 11px; box-shadow: var(--shadow); display: flex; flex-direction: column; min-height: 0; }
  .modal-h { display: flex; align-items: center; gap: 10px; padding: 14px 16px; border-bottom: 1px solid var(--border); }
  .modal-h b { font-size: 14px; }
  .muted { color: var(--muted); }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .search { flex: 1; display: flex; align-items: center; border: 1px solid var(--border-strong); border-radius: 7px; padding: 5px 9px; background: var(--card); margin-left: 14px; }
  .search input { border: 0; outline: 0; background: transparent; color: var(--text); font: inherit; flex: 1; min-width: 0; }
  .search:focus-within { border-color: var(--blue); outline: 3px solid var(--blue-bg); }
  .seg { display: inline-flex; border: 1px solid var(--border); border-radius: 7px; overflow: hidden; }
  .seg button { border: 0; background: transparent; color: var(--muted); padding: 4px 10px; font: inherit; cursor: pointer; }
  .seg button.on { background: var(--blue); color: var(--card); }
  .icon-btn { border: 0; background: transparent; color: var(--muted); padding: 3px; border-radius: 5px; cursor: pointer; display: inline-flex; }
  .icon-btn:hover { background: var(--card-hover); color: var(--text); }
  .none { flex: 1; margin: 0; padding: 24px 16px; color: var(--muted); text-align: center; }
  .foot { padding: 10px 16px; border-top: 1px solid var(--border); color: var(--muted); font-size: 12px; display: flex; gap: 16px; }
</style>
