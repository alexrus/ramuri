<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import type { NewWorktree } from "../generated/NewWorktree";
  import type { RepoId } from "../generated/RepoId";
  import { githubStatuses } from "../stores/github.svelte";
  import { closeAllBranches, select, selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { jobs } from "../stores/jobs.svelte";
  import { openGithubUrl } from "../ipc";
  import OpErrorLine from "../remote/OpErrorLine.svelte";
  import Icon from "../ui/Icon.svelte";
  import DeleteBranchDialog from "../remote/DeleteBranchDialog.svelte";
  import RenameBranchDialog from "../remote/RenameBranchDialog.svelte";
  import { branchMenuItems, followRename, menuCtxFor, renameInfo, runMenuItem } from "../sidebar/branchMenuActions";
  import BranchMenu from "../sidebar/BranchMenu.svelte";
  import { newBranch } from "../sidebar/newBranchState.svelte";
  import { createWorktree } from "../sidebar/newWorktree.svelte";
  import { remoteOps } from "../remote/remoteOps.svelte";
  import { parentOf } from "../stores/worktrees";
  import SwitchDialog from "../sidebar/SwitchDialog.svelte";
  import {
    confirmSwitch,
    OPERATION_TIP,
    startCheckout,
    startSwitch,
    type SwitchRequest,
    type SwitchUi,
  } from "../sidebar/switchFlow";
  import Dialog from "../ui/Dialog.svelte";
  import { waitForHead } from "./afterSwitch";
  import { checkoutName } from "./checkoutName";
  type RemoteMenuId = "checkout" | "checkoutWorktree" | "openPr" | "copyName";
  type RemoteMenuItem = { id: RemoteMenuId; label: string; disabled?: boolean; tooltip?: string };
  import RowActions from "./RowActions.svelte";
  import type { Row, Section } from "./rows";
  import { createAllBranchesData } from "./allBranches.svelte";
  import BranchTable, { type Item, type Sort, type SortKey } from "./BranchTable.svelte";
  import { buildRows, view } from "./rows";

  let { repoId }: { repoId: RepoId } = $props();

  // Filter, scope and sort live in component state: they reset on each open.
  let filter = $state("");
  let scope = $state<"all" | Section>("all");
  // `sort` is what the user picked; `appliedSort` is what the list shows (Author waits for authors).
  let sort = $state<Sort>({ key: "lastCommit", dir: "desc" });
  let appliedSort = $state<Sort>({ key: "lastCommit", dir: "desc" });
  let authorsLoading = $state(false);
  let range = $state<[number, number]>([0, 0]);
  let input: HTMLInputElement | undefined = $state();

  const data = createAllBranchesData(untrack(() => repoId)); // one instance per open: the modal is mounted per repo
  const repoName = $derived(selection.repos.find((r) => r.id === repoId)?.name ?? "");
  const snap = $derived(snapshots.get(repoId));

  const rows = $derived(
    snap?.data ? buildRows(snap.data, githubStatuses[repoId] ?? null, data.remotePrs) : [],
  );
  // Authors the Author sort orders by: a copy taken when it is applied, so authors landing later
  // (scrolling, rows added by a fetch) never move rows one chunk at a time.
  let sortAuthors = $state<Record<string, string>>({});
  const shown = $derived(view(rows, { filter, scope, sort: appliedSort, authors: sortAuthors }));
  const items = $derived<Item[]>([
    ...(shown.base ? [{ kind: "row" as const, row: shown.base.row, match: shown.base.match }] : []),
    ...shown.groups.flatMap((g) => [
      { kind: "group" as const, group: g.group, count: g.rows.length },
      ...g.rows.map((r) => ({ kind: "row" as const, row: r.row, match: r.match })),
    ]),
  ]);

  const repoData = $derived(snap?.data ?? null);
  const operationBusy = $derived((repoData?.operation.kind ?? "none") !== "none");
  const localNames = $derived(repoData?.localBranches.map((b) => b.name) ?? []);
  const localNameFor = (r: Row) => (r.remote === null ? r.name : checkoutName(localNames, r.remote, r.name));

  let dialog = $state<SwitchRequest | null>(null);
  let deleting = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  let menu = $state<{ row: Row; x: number; y: number } | null>(null);
  const ui: SwitchUi = { open: (req) => (dialog = req), close: () => (dialog = null) };

  // Selecting a branch the snapshot does not list yet falls back to the repo: wait for the new head first.
  async function finish(localName: string) {
    await waitForHead(repoId, localName);
    // The modal may have been closed meanwhile; do not override that choice.
    if (selection.value.kind === "allBranches" && selection.value.repoId === repoId)
      await select({ kind: "branch", repoId, name: localName });
  }
  const after = (ok: boolean, localName: string) => (ok ? finish(localName) : undefined);

  function doSwitch(r: Row) {
    if (r.isHead || r.worktree || operationBusy || jobs.busy(repoId)) return;
    void startSwitch(repoId, r.name, repoData, ui).then((ok) => after(ok, r.name));
  }
  function doCheckout(r: Row) {
    if (r.remote === null || operationBusy || jobs.busy(repoId)) return;
    const local = localNameFor(r);
    void startCheckout(repoId, r.remote, r.name, local, repoData, ui).then((ok) => after(ok, local));
  }
  const primary = (r: Row) => (r.group === "remote" ? doCheckout(r) : doSwitch(r));
  const openMenu = (r: Row, e: MouseEvent) => {
    e.preventDefault();
    menu = { row: r, x: e.clientX, y: e.clientY };
  };

  const isMainCheckout = $derived(parentOf(selection.repos, repoId) === null);
  const newWorktree = (spec: NewWorktree) =>
    createWorktree(repoId, spec, (text) => remoteOps.reportWorktree(`card:${repoId}`, repoId, spec.name, text));

  // Errors of ops started here show here, not in the card behind the modal.
  const modalScope = $derived(`allBranches:${repoId}` as const);
  let prError = $state<string | null>(null);
  const reportPrError = (e: unknown) => {
    const message =
      e instanceof Error
        ? e.message
        : typeof e === "string"
          ? e
          : e && typeof e === "object" && "message" in e && typeof e.message === "string"
            ? e.message
            : String(e);
    prError = `Can't open the PR: ${message}`;
  };
  onDestroy(() => remoteOps.dismiss(`allBranches:${untrack(() => repoId)}`, untrack(() => repoId)));

  const localHooks = {
    switchTo: (name: string) => {
      const r = rows.find((x) => x.key === `l:${name}`);
      if (r) doSwitch(r);
    },
    remove: (name: string) => (deleting = name),
    rename: (name: string) => (renaming = name),
    // The new-branch field lives in the card: close the modal, then open it.
    newBranch: (name: string) => {
      const isHead = repoData?.head.kind === "branch" && repoData.head.name === name;
      void closeAllBranches().then(() => newBranch.open(repoId, isHead ? null : name));
    },
    // Like New branch: the modal closes first, so the selection lands on the new worktree and a
    // failure shows in the card's toast.
    checkoutWorktree: (name: string) => void closeAllBranches().then(() => newWorktree({ kind: "existing", name })),
    newBranchWorktree: (name: string) => void closeAllBranches().then(() => newBranch.open(repoId, name, "worktree")),
    get scope() {
      return modalScope;
    },
    prError: reportPrError,
  };
  function remoteItems(r: Row): RemoteMenuItem[] {
    const items: RemoteMenuItem[] = [
      { id: "checkout", label: "Checkout", ...(operationBusy ? { disabled: true, tooltip: OPERATION_TIP } : {}) },
    ];
    // Only a main checkout creates worktrees; a local branch of that name would be checked out instead.
    if (isMainCheckout && r.remote !== null && !localNames.includes(r.name))
      items.push({ id: "checkoutWorktree", label: "Check out in new worktree" });
    if (r.pr) items.push({ id: "openPr", label: `Open PR #${r.pr.number} on GitHub` });
    items.push({ id: "copyName", label: "Copy name" });
    return items;
  }
  function pickRemote(r: Row, id: RemoteMenuId) {
    if (id === "checkout") doCheckout(r);
    else if (id === "checkoutWorktree" && r.remote !== null) {
      const remote = r.remote;
      void closeAllBranches().then(() => newWorktree({ kind: "remote", remote, name: r.name }));
    }
    else if (id === "openPr" && r.pr) {
      prError = null;
      void openGithubUrl(r.pr.url).catch(reportPrError);
    }
    else if (id === "copyName") void navigator.clipboard?.writeText(r.fullName);
  }

  const DEFAULT_DIR: Record<SortKey, "asc" | "desc"> = { name: "asc", lastCommit: "desc", author: "asc" };
  function toggleSort(key: SortKey) {
    sort =
      sort.key === key
        ? { key, dir: sort.dir === "asc" ? "desc" : "asc" }
        : { key, dir: DEFAULT_DIR[key] };
    void applySort();
  }

  // Author sort waits for every author, so rows do not jump while chunks land.
  let sortSeq = 0;
  // SHAs an Author sort already asked for: one with no answer is not asked again in a loop.
  const asked = new Set<string>();
  async function applySort() {
    const mine = ++sortSeq;
    if (sort.key !== "author") {
      authorsLoading = false;
      appliedSort = sort;
      return;
    }
    authorsLoading = true;
    const shas = rows.map((r) => r.tipSha);
    for (const s of shas) asked.add(s);
    await data.loadAuthors(shas);
    // A newer pick made meanwhile wins.
    if (mine !== sortSeq) return;
    sortAuthors = { ...data.authors };
    appliedSort = sort;
    authorsLoading = false;
  }

  // Rows added while Author sort is on (a fetch): load their authors, then place them in one step.
  $effect(() => {
    if (appliedSort.key !== "author" || authorsLoading) return;
    if (rows.some((r) => !asked.has(r.tipSha))) untrack(() => void applySort());
  });
  function retryAuthors() {
    const done = data.retryFailed();
    // Author sort re-applies once the retried chunks settle (it awaits the same requests).
    if (sort.key === "author") void applySort();
    else void done;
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

  const SCOPES: ["all" | Section, string][] = [
    ["all", "All"],
    ["synced", "Synced"],
    ["local", "Local only"],
    ["remote", "Remote only"],
  ];
</script>

<!-- Menus and child dialogs render inside the Dialog, so the modal never makes them inert. -->
<Dialog label="All branches" onCancel={() => void closeAllBranches()}>
  {#snippet children()}
  <div class="modal">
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
    {#if rows.length === 0}
      <p class="none">No branches</p>
    {/if}
    <!-- The pinned base row keeps the table visible even when no group survives scope/filter. -->
    {#if rows.length > 0 && (!shown.empty || shown.base)}
      <BranchTable
        {items}
        authors={data.authors}
        {sort}
        {authorsLoading}
        authorsFailed={data.failed.size > 0}
        onRetryAuthors={retryAuthors}
        onSort={toggleSort} onRange={(s, e) => (range = [s, e])} onOpen={primary} onMenu={openMenu}>
        {#snippet actions(r)}
          <RowActions
            row={r}
            localName={localNameFor(r)}
            {operationBusy}
            onSwitch={() => doSwitch(r)}
            onDelete={() => (deleting = r.name)}
            onCheckout={() => doCheckout(r)}
          />
        {/snippet}
      </BranchTable>
    {/if}
    {#if shown.empty && filter}
      <p class="none">No branches match <code>{filter}</code></p>
    {:else if shown.empty}
      <p class="none">No branches in this view</p>
    {/if}
    <OpErrorLine scope={modalScope} {repoId} />
    {#if prError}
      <div class="pr-err" role="alert">
        <span class="msg">{prError}</span>
        <button class="x" aria-label="Dismiss" onclick={() => (prError = null)}><Icon name="x" /></button>
      </div>
    {/if}
    <div class="foot">
      <span>{shown.total} branches</span>
      <span>Double click = switch / checkout</span>
      <span>Right click = branch context menu</span>
    </div>
  </div>
  {#if menu}
    {@const m = menu}
    {#if m.row.group === "local" && repoData}
      <BranchMenu
        title={m.row.name}
        items={branchMenuItems(menuCtxFor(repoId, m.row.name, repoData))}
        x={m.x}
        y={m.y}
        onPick={(id) => {
          // A new Open / Create PR attempt replaces the last one's error.
          if (id === "openPr" || id === "createPr") prError = null;
          runMenuItem(repoId, m.row.name, id, localHooks);
        }}
        onClose={() => (menu = null)}
      />
    {:else if m.row.group === "remote"}
      <BranchMenu
        title={m.row.fullName}
        items={remoteItems(m.row)}
        x={m.x}
        y={m.y}
        onPick={(id) => pickRemote(m.row, id)}
        onClose={() => (menu = null)}
      />
    {/if}
  {/if}
  {#if deleting}
    <DeleteBranchDialog {repoId} branch={deleting} base={repoData?.base?.name ?? null} onClose={() => (deleting = null)} />
  {/if}
  {#if renaming}
    {@const old = renaming}
    <RenameBranchDialog
      {repoId}
      branch={old}
      {...renameInfo(repoId, old, repoData)}
      onRenamed={(n) => void followRename(repoId, old, n)}
      onClose={() => (renaming = null)}
    />
  {/if}
  {#if dialog}
    <SwitchDialog
      req={dialog}
      onCancel={() => (dialog = null)}
      onConfirm={(mode) => {
        const req = dialog;
        if (req) return confirmSwitch(req, mode, ui).then((ok) => after(ok, req.target));
      }}
    />
  {/if}
  {/snippet}
</Dialog>

<style>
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
  .pr-err { display: flex; align-items: center; gap: 10px; border-top: 1px solid var(--border); background: var(--diff-del); color: var(--red); padding: 6px 16px; font-size: 12.5px; }
  .pr-err .msg { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .pr-err .x { font: inherit; font-size: 15px; line-height: 1; border: none; background: none; color: var(--muted); cursor: pointer; padding: 0 4px; display: inline-flex; align-items: center; }
  .foot { padding: 10px 16px; border-top: 1px solid var(--border); color: var(--muted); font-size: 12px; display: flex; gap: 16px; }
</style>
