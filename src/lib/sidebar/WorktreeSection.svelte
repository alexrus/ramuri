<script lang="ts">
  import type { RepoData } from "../generated/RepoData";
  import type { RepoId } from "../generated/RepoId";
  import type { RepoInfo } from "../generated/RepoInfo";
  import { features } from "../features";
  import { pruneWorktrees } from "../ipc";
  import { branchGitHub } from "../stores/github.svelte";
  import { requestRemoveWorktree } from "../stores/removeWorktree.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { snapshots } from "../stores/snapshots.svelte";
  import { terminalsFor } from "../stores/terminals.svelte";
  import { childrenOf } from "../stores/worktrees";
  import { openTerminalFor, requestCloseTerminal } from "../terminals/actions";
  import { prItem, runPrItem } from "./branchMenuActions";
  import NewBranchField from "./NewBranchField.svelte";
  import TerminalRow from "./TerminalRow.svelte";
  import WorktreeMenu from "./WorktreeMenu.svelte";
  import { openWorktreeInEditor, removeBlockedReason, revealWorktree } from "./worktreeActions";
  import WorktreeRowView from "./WorktreeRow.svelte";
  import { worktreeRows, type WorktreeRow } from "./worktreeRows";

  let {
    parent,
    data,
    newField = null,
  }: {
    parent: RepoInfo;
    data: RepoData;
    /** The inline field for a new branch in a new worktree; the section shows while it is open, even with no rows. */
    newField?: { from: string; onSubmit: (name: string) => void; onCancel: () => void } | null;
  } = $props();

  const rows = $derived(
    worktreeRows(
      data,
      childrenOf(selection.repos, parent.id),
      (id) => snapshots.get(id)?.data ?? null,
      (branch) => branchGitHub(parent.id, branch)?.checks ?? "none",
    ),
  );
  const sel = $derived(selection.value);
  let menu = $state<{ row: WorktreeRow; x: number; y: number } | null>(null);

  const isSelected = (r: WorktreeRow) =>
    r.repoId !== null && sel.kind === "branch" && sel.repoId === r.repoId && sel.name === r.selectName;
  const selectedTerminal = (id: RepoId) => (sel.kind === "terminal" && sel.repoId === id ? sel.terminalId : null);
  const newTerminal = (id: RepoId) => void openTerminalFor(id).catch((e) => console.error("open_terminal failed", e));

  function pick(r: WorktreeRow, id: "newTerminal" | "reveal" | "editor" | "openPr" | "createPr" | "remove" | "prune") {
    if (id === "prune") return void pruneWorktrees(parent.id).catch((e) => console.error("prune_worktrees failed", e));
    // The branch's GitHub data lives under the parent.
    if (id === "openPr" || id === "createPr") return runPrItem(parent.id, r.selectName, id);
    if (r.repoId === null) return;
    if (id === "newTerminal") newTerminal(r.repoId);
    else if (id === "reveal") revealWorktree(r.repoId);
    else if (id === "editor") void openWorktreeInEditor(r.repoId);
    else requestRemoveWorktree(r.repoId);
  }
</script>

{#if rows.length > 0 || newField}
  <div class="sub-h"><span>Worktrees &middot; {rows.length}</span></div>
  {#if newField}
    <NewBranchField repoId={parent.id} {data} from={newField.from} onSubmit={newField.onSubmit} onCancel={newField.onCancel} />
  {/if}
  {#each rows as r (r.root)}
    <WorktreeRowView
      row={r}
      selected={isSelected(r)}
      onSelect={() => r.repoId !== null && !r.missing && void select({ kind: "branch", repoId: r.repoId, name: r.selectName })}
      onNewTerminal={() => r.repoId !== null && newTerminal(r.repoId)}
      onContextMenu={(e) => {
        // Rows whose child entry is not created yet have nothing to act on.
        if (r.repoId === null && !r.missing) return;
        e.preventDefault();
        menu = { row: r, x: e.clientX, y: e.clientY };
      }}
    />
    {#if r.repoId !== null && features.terminals}
      {@const id = r.repoId}
      <div class="nested">
        {#each terminalsFor(id) as t (t.id)}
          <TerminalRow
            terminal={t}
            selected={selectedTerminal(id) === t.id}
            onSelect={() => void select({ kind: "terminal", repoId: id, terminalId: t.id })}
            onClose={() => requestCloseTerminal(t)}
          />
        {/each}
      </div>
    {/if}
  {/each}
  {#if menu}
    {@const m = menu}
    <WorktreeMenu
      folder={m.row.folder}
      missing={m.row.missing}
      pr={prItem(parent.id, m.row.selectName, data)}
      removeBlocked={m.row.repoId === null
        ? null
        : removeBlockedReason(m.row.repoId, snapshots.get(m.row.repoId)?.data?.worktree.changedPaths ?? 0)}
      x={m.x}
      y={m.y}
      onPick={(id) => pick(m.row, id)}
      onClose={() => (menu = null)}
    />
  {/if}
{/if}

<style>
  .sub-h {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 8px 2px calc(8px + var(--card-inset, 0px));
    font-size: 10.5px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
  }
  .nested :global(.row) {
    padding-left: calc(26px + var(--card-inset, 0px));
  }
</style>
