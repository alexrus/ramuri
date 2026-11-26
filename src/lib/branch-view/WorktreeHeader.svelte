<script lang="ts">
  import type { RepoInfo } from "../generated/RepoInfo";
  import { requestRemoveWorktree } from "../stores/removeWorktree.svelte";
  import { runningTerminals } from "../stores/terminals.svelte";
  import BranchMenu from "../sidebar/BranchMenu.svelte";
  import { openWorktreeInEditor, revealWorktree } from "../sidebar/worktreeActions";

  let { repo, changes, part }: { repo: RepoInfo; changes: number; part: "path" | "menu" } = $props();

  type Id = "reveal" | "editor" | "remove";
  let menu = $state<{ x: number; y: number } | null>(null);

  // Remove is blocked while the worktree has work in it: a running terminal or anything in Changes.
  const blocked = $derived(
    runningTerminals(repo.id).length > 0
      ? "A terminal is running in this worktree"
      : changes > 0
        ? "Commit or discard the changes first"
        : null,
  );
  const items = $derived<{ id: Id; label: string; disabled?: boolean; tooltip?: string; separatorBefore?: boolean; danger?: boolean }[]>([
    { id: "reveal", label: "Reveal in Finder" },
    { id: "editor", label: "Open in editor" },
    {
      id: "remove",
      label: "Remove worktree…",
      separatorBefore: true,
      danger: true,
      ...(blocked ? { disabled: true, tooltip: blocked } : {}),
    },
  ]);

  function pick(id: Id) {
    if (id === "reveal") revealWorktree(repo.id);
    else if (id === "editor") void openWorktreeInEditor(repo.id);
    else requestRemoveWorktree(repo.id);
  }
  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4 };
  }
</script>

{#if part === "path"}
  <div class="wt-path"><span class="wtag">worktree</span><span class="path" title={repo.root}>{repo.root}</span></div>
{:else}
  <button class="more" aria-label="Worktree actions" title="Worktree actions" onpointerdown={(e) => e.stopPropagation()} onclick={open}>⋯</button>
  {#if menu}
    <BranchMenu title={repo.name} {items} x={menu.x} y={menu.y} onPick={pick} onClose={() => (menu = null)} />
  {/if}
{/if}

<style>
  .wt-path { display: flex; gap: 6px; align-items: center; font-size: 11.5px; color: var(--muted); font-family: ui-monospace, Menlo, monospace; min-width: 0; }
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .wtag { font-size: 10.5px; padding: 1px 6px; border-radius: 4px; color: var(--wt); background: var(--wt-bg); border: 1px solid color-mix(in srgb, var(--wt) 35%, transparent); flex: none; font-family: inherit; }
  .more { font: inherit; font-size: 14px; line-height: 1; padding: 2px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .more:hover { background: var(--card-hover); }
</style>
