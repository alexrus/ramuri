<script lang="ts">
  import type { AgentInfo } from "../generated/AgentInfo";
  import type { RepoId } from "../generated/RepoId";
  import { sortAgents } from "../agents/logic";
  import { clock } from "../ui/clock.svelte";
  import AgentRow from "./AgentRow.svelte";

  let {
    cardId,
    agents,
    worktreeNames,
    selectedSessionId,
    showCacheTimer,
    showHint,
    now,
    onSelect,
    onDismissHint,
    onOpenSettings,
  }: {
    cardId: RepoId;
    agents: AgentInfo[];
    worktreeNames: Map<RepoId, string>;
    selectedSessionId: string | null;
    showCacheTimer: boolean;
    showHint: boolean;
    /** Defaults to the shared 30 s clock. */
    now?: Date;
    onSelect: (sessionId: string) => void;
    onDismissHint: () => void;
    onOpenSettings: () => void;
  } = $props();

  const t = $derived(now ?? clock.now);
  const sorted = $derived(sortAgents(agents));
</script>

{#if agents.length > 0}
  <div class="sub-h"><span>Agents &middot; {agents.length}</span></div>
  {#if showHint}
    <div class="hint-line">
      Install Claude Code hooks to see exactly when an agent needs permission.
      <button class="link" data-no-drag onclick={onOpenSettings}>Settings</button>
      <button class="link" data-no-drag onclick={onDismissHint}>Dismiss</button>
    </div>
  {/if}
  {#each sorted as a (a.sessionId)}
    <AgentRow
      agent={a}
      worktreeName={a.repoId === cardId ? null : (worktreeNames.get(a.repoId) ?? null)}
      selected={selectedSessionId === a.sessionId}
      {showCacheTimer}
      now={t}
      onSelect={() => onSelect(a.sessionId)}
    />
  {/each}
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
  .hint-line {
    padding: 2px 8px 4px calc(8px + var(--card-inset, 0px));
    font-size: 11px;
    line-height: 1.4;
    color: var(--muted);
  }
  /* consecutive orange "needs you" rows would otherwise merge into one block */
  :global(.row.ag.wait + .row.ag.wait) {
    margin-top: 3px;
  }
  .link {
    all: unset;
    cursor: pointer;
    color: var(--blue);
    margin-left: 6px;
  }
  .link:hover {
    text-decoration: underline;
  }
</style>
