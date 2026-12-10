<script lang="ts">
  import type { AgentInfo } from "../generated/AgentInfo";
  import type { RepoId } from "../generated/RepoId";
  import { isWaiting, sortAgents } from "../agents/logic";
  import { clock } from "../ui/clock.svelte";
  import AgentRow from "./AgentRow.svelte";
  import SectionHeader from "./SectionHeader.svelte";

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
    collapsed = false,
    onToggleCollapsed = () => {},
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
    collapsed?: boolean;
    onToggleCollapsed?: () => void;
  } = $props();

  const t = $derived(now ?? clock.now);
  const sorted = $derived(sortAgents(agents));
  const waiting = $derived(agents.some(isWaiting));
</script>

{#if agents.length > 0}
  <SectionHeader title="Agents" count={agents.length} {collapsed} onToggle={onToggleCollapsed}>
    <!-- trailing, not indicator: the tag sits at the right edge -->
    {#snippet trailing()}
      {#if collapsed && waiting}<span class="tag tag-wait">needs you</span>{/if}
    {/snippet}
  </SectionHeader>
  {#if !collapsed}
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
{/if}

<style>
  /* same look as the row tag in AgentRow.svelte */
  .tag {
    flex: none;
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0;
    text-transform: none;
    padding: 0 6px;
    border-radius: 9px;
    white-space: nowrap;
  }
  .tag-wait {
    background: var(--orange);
    color: #fff;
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
