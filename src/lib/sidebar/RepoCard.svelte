<script lang="ts">
  import { untrack } from "svelte";
  import type { RepoInfo } from "../generated/RepoInfo";
  import type { ContainerKey } from "../generated/ContainerKey";
  import { features } from "../features";
  import { branchGitHub } from "../stores/github.svelte";
  import { patchRepoState, repoStates } from "../stores/repoStates.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { selectionRepoId } from "../stores/selection-logic";
  import { snapshots } from "../stores/snapshots.svelte";
  import { openTerminalFor, requestCloseTerminal } from "../terminals/actions";
  import { jobs } from "../stores/jobs.svelte";
  import { terminalsFor } from "../stores/terminals.svelte";
  import { groupsFor } from "../stores/containers.svelte";
  import ComposeGroupRow from "../docker/ComposeGroupRow.svelte";
  import ContainerRow from "../docker/ContainerRow.svelte";
  import { composeFileRel } from "../docker/composeFile";
  import DeclaredServiceRow from "../docker/DeclaredServiceRow.svelte";
  import type { ComposeGroup } from "../generated/ComposeGroup";
  import type { ContainerInfo } from "../generated/ContainerInfo";
  import { containerAction, groupAction, openContainerShell, openInEditor } from "../ipc";
  import { openSettings } from "../stores/selection.svelte";
  import { agentsForCard, cardCounts } from "../agents/logic";
  import { clock } from "../ui/clock.svelte";
  import { allAgents, hooksHintNeeded, hooksStatus } from "../stores/agents.svelte";
  import { patchSettings, settings } from "../stores/settings.svelte";
  import { childrenOf } from "../stores/worktrees";
  import AgentSection from "./AgentSection.svelte";
  import { actionLog, attempt, containerScope, dockerOps, groupScope, runAction } from "../docker/dockerOps.svelte";
  import { containerMenuItems, groupMenuItems, notCreatedGroupMenuItems, type ContainerMenuId, type GroupMenuId, type NotCreatedMenuId } from "../docker/rowMenu";
  import { allBranchesCount, inProgressRows } from "./inProgress";
  import { cardRows } from "./cardRows";
  import CardHeader from "./CardHeader.svelte";
  import CardStates from "./CardStates.svelte";
  import BranchRow from "./BranchRow.svelte";
  import TerminalRow from "./TerminalRow.svelte";
  import WorktreeSection from "./WorktreeSection.svelte";
  import InProgress from "./InProgress.svelte";
  import type { SectionKey } from "./sections";
  import SwitchDialog from "./SwitchDialog.svelte";
  import NewBranchField from "./NewBranchField.svelte";
  import BranchMenu from "./BranchMenu.svelte";
  import CardToast from "./CardToast.svelte";
  import DeleteBranchDialog from "../remote/DeleteBranchDialog.svelte";
  import RenameBranchDialog from "../remote/RenameBranchDialog.svelte";
  import { remoteOps } from "../remote/remoteOps.svelte";
  import type { MenuItem } from "./menu";
  import { branchMenuItems, followRename, menuCtxFor, renameInfo, runMenuItem } from "./branchMenuActions";
  import { newBranch } from "./newBranchState.svelte";
  import { createWorktree, worktreeBusy } from "./newWorktree.svelte";
  import { confirmSwitch, startCreate, startSwitch, type SwitchRequest, type SwitchUi } from "./switchFlow";

  let { repo, onDeactivate }: { repo: RepoInfo; onDeactivate: () => void } = $props();

  // "Show N more" is per card and in-memory only.
  let expanded = $state(false);

  const rs = $derived(repoStates.get(repo.id) ?? { cardCollapsed: false, grouping: true, collapsedFolders: [] as string[], collapsedComposeGroups: [] as string[], expandedComposeGroups: [] as string[], collapsedSections: [] as string[] });
  const status = $derived(snapshots.get(repo.id)?.status ?? null);
  const data = $derived(snapshots.get(repo.id)?.data ?? null);
  const missing = $derived(status?.kind === "error" && status.errorKind === "folderMissing");
  const unreadable = $derived(status?.kind === "error" && status.errorKind === "unreadable");
  const showStates = $derived(status?.kind === "firstLoad" ? !data : status?.kind === "error");
  const rows = $derived(data ? cardRows(data) : null);
  const terminals = $derived(terminalsFor(repo.id));
  const groups = $derived(features.docker ? groupsFor(repo.id) : []);
  const progress = $derived(
    data
      ? inProgressRows(
          data,
          {
            grouping: rs.grouping,
            collapsedFolders: rs.collapsedFolders,
            branch: (name) => branchGitHub(repo.id, name),
            expanded,
          },
          8,
        )
      : null,
  );
  const sel = $derived(selection.value);
  const selRepo = $derived(selectionRepoId(sel));
  const isSel = $derived(selRepo === repo.id);
  const selectedBranch = $derived(sel.kind === "branch" && sel.repoId === repo.id ? sel.name : null);
  const selectedTerminal = $derived(sel.kind === "terminal" && sel.repoId === repo.id ? sel.terminalId : null);
  const selectedGroup = $derived(sel.kind === "composeGroup" && sel.repoId === repo.id ? sel.project : null);
  const isSelectedContainer = (k: ContainerKey) =>
    sel.kind === "container" &&
    sel.repoId === repo.id &&
    sel.key.project === k.project &&
    sel.key.service === k.service &&
    sel.key.number === k.number;
  const children = $derived(childrenOf(selection.repos, repo.id));
  const cfg = $derived(settings.value);
  const cardAgents = $derived(
    agentsForCard(
      allAgents(),
      repo.id,
      children.map((c) => c.id),
      {
        cacheWarm: cfg?.agentsShowCacheWarm ?? true,
        open: cfg?.agentsShowOpen ?? true,
        desktop: cfg?.agentsShowDesktop ?? false,
      },
      clock.now,
    ),
  );
  const agentCounts = $derived(cardCounts(cardAgents));
  const worktreeNames = $derived(new Map(children.map((c) => [c.id, c.name] as const)));
  const showAgentHint = $derived(
    hooksHintNeeded(hooksStatus.value) && !(cfg?.ui.agentsHintDismissed ?? false),
  );
  const selectedAgent = $derived(sel.kind === "agent" && sel.repoId === repo.id ? sel.sessionId : null);
  const counts = (name: string) => {
    const u = data?.localBranches.find((b) => b.name === name)?.upstream;
    return { ahead: u?.ahead ?? 0, behind: u?.behind ?? 0 };
  };

  const selectBranch = (name: string) => void select({ kind: "branch", repoId: repo.id, name });
  const busy = $derived(jobs.busy(repo.id));

  let dialog = $state<SwitchRequest | null>(null);
  const ui: SwitchUi = {
    open: (req) => (dialog = req),
    close: () => (dialog = null),
  };
  let deleting = $state<string | null>(null);
  let renaming = $state<string | null>(null);
  let menu = $state<{ name: string; x: number; y: number } | null>(null);
  /** Right-click menu of a Docker row; actions run without opening the panel. */
  let dockerMenu = $state<
    ({ kind: "container"; c: ContainerInfo } | { kind: "group"; project: string } | { kind: "notCreated"; group: ComposeGroup }) & { x: number; y: number } | null
  >(null);

  async function pickContainer(c: ContainerInfo, id: ContainerMenuId) {
    dockerMenu = null;
    const key = c.key;
    const scope = containerScope(repo.id, key);
    // A failure selects the row so its panel shows the error toast, unless a panel that shows it
    // is already open (this container, or its group: reselecting would unmount it and drop the error).
    const showError = () => {
      const shown =
        sel.kind === "composeGroup" ? sel.repoId === repo.id && sel.project === key.project : isSelectedContainer(key);
      if (!shown) void select({ kind: "container", repoId: repo.id, key });
    };
    if (id === "shell") {
      const err = await attempt(scope, "open_container_shell", async () => {
        const terminalId = await openContainerShell(repo.id, key);
        await select({ kind: "terminal", repoId: repo.id, terminalId });
      });
      if (err) showError();
      return;
    }
    if (await dockerOps.run(scope, id, () => containerAction(repo.id, key, id))) showError();
  }

  async function pickGroup(project: string, id: GroupMenuId) {
    dockerMenu = null;
    const err = await dockerOps.run(groupScope(repo.id, project), id, () => groupAction(repo.id, project, id));
    if (err && selectedGroup !== project) void select({ kind: "composeGroup", repoId: repo.id, project });
  }
  async function pickNotCreated(g: ComposeGroup, id: NotCreatedMenuId) {
    dockerMenu = null;
    const scope = groupScope(repo.id, g.project);
    if (id === "up") {
      // Show the panel: its Up button is busy and the output streams into its strip.
      if (selectedGroup !== g.project) void select({ kind: "composeGroup", repoId: repo.id, project: g.project });
      await runAction(scope, "up", actionLog(scope), true, (channel) => groupAction(repo.id, g.project, "up", channel));
      return;
    }
    // Same call as the panel's "Open compose file": path relative to the repo root.
    const rel = g.configFiles[0] ? composeFileRel(repo.root, g.configFiles[0]) : null;
    if (!rel) return;
    await attempt(scope, "open_in_editor", () => openInEditor(repo.id, rel));
  }
  const activeName = $derived(rows?.active.selectName ?? null);
  const fieldOpen = $derived(newBranch.value?.repoId === repo.id && newBranch.value.mode === "switch");
  // Only a main checkout with a commit can add a worktree (git has nothing to check out on an unborn HEAD).
  const canNewWorktree = $derived(repo.parent === null && !!data && data.head.kind !== "unborn");
  const worktreeField = $derived.by(() => {
    const nb = newBranch.value;
    if (nb?.repoId !== repo.id || nb.mode !== "worktree" || !data) return null;
    const from = nb.from ?? data.base?.name ?? activeName ?? "HEAD";
    return {
      from,
      onSubmit: (name: string) => {
        newBranch.close();
        void createWorktree(repo.id, { kind: "new", name, from }, (text) => remoteOps.reportWorktree(scope, repo.id, name, text));
      },
      onCancel: () => newBranch.close(),
    };
  });
  // The worktree field lives in the Worktrees section, which a collapsed card hides: expand on
  // every open (header button, row menu, All branches). Only a new open re-runs this, so the
  // user can still collapse the card while the field is open.
  $effect(() => {
    const nb = newBranch.value;
    if (nb?.repoId !== repo.id || nb.mode !== "worktree") return;
    const { cardCollapsed, collapsedSections } = untrack(() => rs);
    const patch: { cardCollapsed?: false; collapsedSections?: string[] } = {};
    if (cardCollapsed) patch.cardCollapsed = false;
    if (collapsedSections.includes("worktrees")) patch.collapsedSections = collapsedSections.filter((k) => k !== "worktrees");
    if (Object.keys(patch).length > 0) void patchRepoState(repo.id, patch);
  });
  const openNewWorktree = () => {
    // A fresh line of work: from the base branch, not the active one.
    newBranch.open(repo.id, data?.base?.name ?? activeName, "worktree");
  };

  const openSwitch = (name: string) => {
    if (name === activeName || busy || data?.operation.kind !== "none") return;
    // Checked out in a linked worktree: git refuses the switch (same guard as the menu).
    if (data.localBranches.find((b) => b.name === name)?.checkedOutIn) return;
    void startSwitch(repo.id, name, data, ui);
  };
  const openMenu = (name: string, e: MouseEvent) => {
    e.preventDefault();
    menu = { name, x: e.clientX, y: e.clientY };
  };
  const menuItems = (name: string) => (data ? branchMenuItems(menuCtxFor(repo.id, name, data)) : []);
  const scope = $derived(`card:${repo.id}` as const);
  const stale = $derived(repoStates.get(repo.id)?.lastFetch?.ok === false);
  // Pull is refused during a merge or rebase (spec: Pull disabled).
  const hooks = $derived({
    switchTo: openSwitch,
    newBranch: (name: string) => {
      if (name === activeName && !rows?.active.canNewBranch) return;
      newBranch.open(repo.id, name === activeName ? null : name);
    },
    checkoutWorktree: (name: string) =>
      void createWorktree(repo.id, { kind: "existing", name }, (text) => remoteOps.reportWorktree(scope, repo.id, name, text)),
    newBranchWorktree: (name: string) => newBranch.open(repo.id, name, "worktree"),
    remove: (name: string) => (deleting = name),
    rename: (name: string) => (renaming = name),
    scope,
  });
  const pickMenu = (name: string, id: MenuItem["id"]) => runMenuItem(repo.id, name, id, hooks);
  const submitNew = async (name: string) => {
    const from = newBranch.value?.from ?? null;
    newBranch.close();
    await startCreate(repo.id, name, from, data, ui);
  };

  // Entries for projects that no longer exist are dropped here (prune on toggle).
  const toggleGroup = (project: string) => {
    const live = new Set(groups.map((g) => g.project));
    // Prune both lists so a group that flips between real and not created leaves no stale entry.
    const collapsed = rs.collapsedComposeGroups.filter((p) => live.has(p));
    const expanded = rs.expandedComposeGroups.filter((p) => live.has(p));
    const flip = (list: string[]) => (list.includes(project) ? list.filter((p) => p !== project) : [...list, project]);
    // Not-created groups start collapsed: their toggle edits the expanded list instead.
    if (groups.find((g) => g.project === project)?.notCreated) {
      void patchRepoState(repo.id, { collapsedComposeGroups: collapsed, expandedComposeGroups: flip(expanded) });
    } else {
      void patchRepoState(repo.id, { collapsedComposeGroups: flip(collapsed), expandedComposeGroups: expanded });
    }
  };

  const isClosed = (k: SectionKey) => rs.collapsedSections.includes(k);
  const toggleSection = (k: SectionKey) => {
    const cur = rs.collapsedSections;
    void patchRepoState(repo.id, { collapsedSections: cur.includes(k) ? cur.filter((x) => x !== k) : [...cur, k] });
  };

  const toggleFolder = (prefix: string) => {
    const cur = rs.collapsedFolders;
    const next = cur.includes(prefix) ? cur.filter((p) => p !== prefix) : [...cur, prefix];
    void patchRepoState(repo.id, { collapsedFolders: next });
  };
</script>

<div class="card" class:err-card={missing || unreadable} class:busy class:collapsed={rs.cardCollapsed} class:sel={isSel} data-repo-id={repo.id}>
  <!-- Never put a filter or transform on .card: it would become the containing block for
       position: fixed children (BranchMenu, SwitchDialog), which live outside .body. -->
  <div class="body">
  <CardHeader
    name={repo.name}
    collapsed={rs.cardCollapsed}
    selected={isSel}
    waiting={agentCounts.waiting}
    working={agentCounts.working}
    onToggleCollapsed={() => void patchRepoState(repo.id, { cardCollapsed: !rs.cardCollapsed })}
    onSelect={() => void select({ kind: "repo", repoId: repo.id })}
    onNewTerminal={() => void openTerminalFor(repo.id).catch((e) => console.error("open_terminal failed", e))}
    onNewWorktree={canNewWorktree ? openNewWorktree : undefined}
    newWorktreeBusy={worktreeBusy.has(repo.id)}
    {onDeactivate}
  />
  {#if showStates && status && (!rs.cardCollapsed || status.kind === "error")}
    <CardStates {repo} {status} />
  {/if}
  {#if rows && !missing}
   <div class="last-good" class:dim={unreadable}>
    {#if rows.base && !rs.cardCollapsed}
      <BranchRow
        variant="base"
        label={rows.base.name}
        title={rows.base.name}
        iconTone="passed"
        isBase
        ahead={rows.base.ahead}
        behind={rows.base.behind}
        selected={selectedBranch === rows.base.name}
        onSelect={() => selectBranch(rows.base!.name)}
        onOpen={() => openSwitch(rows.base!.name)}
        onContextMenu={(e) => openMenu(rows.base!.name, e)}
      />
    {/if}
    <BranchRow
      variant="active"
      label={rows.active.label}
      title={rows.active.title}
      badges={rows.active.badges}
      isBase={rows.active.isBase}
      added={rows.active.added}
      removed={rows.active.removed}
      ahead={rows.active.ahead}
      behind={rows.active.behind}
      checks={branchGitHub(repo.id, rows.active.selectName)?.checks ?? "none"}
      selected={selectedBranch === rows.active.selectName}
      onSelect={() => selectBranch(rows.active.selectName)}
      onContextMenu={(e) => openMenu(rows.active.selectName, e)}
      {stale}
    >
      {#snippet trailing()}
        {#if rows.active.canNewBranch}
          <button
            class="newb-btn"
            data-no-drag
            aria-label="New branch"
            title="New branch"
            onclick={(e) => {
              e.stopPropagation();
              newBranch.open(repo.id, null);
            }}
            ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3v12" /><circle cx="18" cy="6" r="3" /><circle cx="6" cy="18" r="3" /><path d="M15 6a9 9 0 0 0-9 9" /><path d="M18 15v6" /><path d="M21 18h-6" /></svg></button
          >
        {/if}
      {/snippet}
    </BranchRow>
    {#if fieldOpen}
      <NewBranchField
        repoId={repo.id}
        {data}
        from={newBranch.value?.from ?? null}
        onSubmit={(n) => void submitNew(n)}
        onCancel={() => newBranch.close()}
      />
    {/if}
    {#if !rs.cardCollapsed}
      <div class="hl" aria-hidden="true"></div>
      {#each terminals as t (t.id)}
        <TerminalRow
          terminal={t}
          selected={selectedTerminal === t.id}
          onSelect={() => void select({ kind: "terminal", repoId: repo.id, terminalId: t.id })}
          onClose={() => requestCloseTerminal(t)}
        />
      {/each}
      {#each groups as g (g.project)}
        {@const closed = g.notCreated ? !rs.expandedComposeGroups.includes(g.project) : rs.collapsedComposeGroups.includes(g.project)}
        <ComposeGroupRow group={g} collapsed={closed} selected={selectedGroup === g.project} onToggle={() => toggleGroup(g.project)} onSelect={() => void select({ kind: "composeGroup", repoId: repo.id, project: g.project })} onContextMenu={(e) => (dockerMenu = g.notCreated ? { kind: "notCreated", group: g, x: e.clientX, y: e.clientY } : { kind: "group", project: g.project, x: e.clientX, y: e.clientY })} />
        {#if !closed && g.notCreated}
          {#each g.declaredServices as name (name)}
            <DeclaredServiceRow {name} onSelect={() => void select({ kind: "composeGroup", repoId: repo.id, project: g.project })} />
          {/each}
        {:else if !closed}
          {#each g.containers as c (c.id)}
            <ContainerRow container={c} selected={isSelectedContainer(c.key)} onSelect={() => void select({ kind: "container", repoId: repo.id, key: c.key })} onContextMenu={(e) => (dockerMenu = { kind: "container", c, x: e.clientX, y: e.clientY })} />
          {/each}
        {/if}
      {/each}
      <AgentSection
        cardId={repo.id}
        agents={cardAgents}
        {worktreeNames}
        selectedSessionId={selectedAgent}
        showCacheTimer={cfg?.agentsShowCacheTimer ?? true}
        showHint={showAgentHint}
        onSelect={(sessionId) => void select({ kind: "agent", repoId: repo.id, sessionId })}
        onDismissHint={() => void patchSettings({ ui: { agentsHintDismissed: true } }).catch((e) => console.error("update_settings failed", e))}
        onOpenSettings={() => void openSettings("agents").catch((e) => console.error("open settings failed", e))}
        collapsed={isClosed("agents")}
        onToggleCollapsed={() => toggleSection("agents")}
      />
      {#if data}
        <WorktreeSection
          parent={repo}
          {data}
          newField={worktreeField}
          collapsed={isClosed("worktrees")}
          onToggleCollapsed={() => toggleSection("worktrees")}
        />
      {/if}
      {#if progress && progress.total > 0}
        <InProgress
          repoId={repo.id}
          total={progress.total}
          rows={progress.rows}
          hiddenCount={progress.hiddenCount}
          grouping={rs.grouping}
          collapsed={isClosed("inProgress")}
          worst={progress.worst}
          onToggleCollapsed={() => toggleSection("inProgress")}
          ahead={counts}
          onToggleGrouping={() => void patchRepoState(repo.id, { grouping: !rs.grouping })}
          onToggleFolder={toggleFolder}
          onSelectBranch={selectBranch}
          onOpenBranch={openSwitch}
          onBranchMenu={openMenu}
          onMore={() => (expanded = true)}
        />
      {/if}
      {#if data}
        {@const clickable = features.allBranchesModal}
        <div
          class="row allb"
          class:clickable
          class:selected={sel.kind === "allBranches" && sel.repoId === repo.id}
          role="button"
          tabindex={clickable ? 0 : -1}
          onclick={() => clickable && void select({ kind: "allBranches", repoId: repo.id })}
          onkeydown={(e) => clickable && e.key === "Enter" && void select({ kind: "allBranches", repoId: repo.id })}
        >
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
            ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
          >
          <span class="lbl">All branches</span>
          <span class="meta">&middot; {allBranchesCount(data)}</span>
        </div>
        {#if features.files}
          <div
            class="row allb clickable"
            class:selected={sel.kind === "files" && sel.repoId === repo.id}
            role="button"
            tabindex="0"
            onclick={() => void select({ kind: "files", repoId: repo.id, source: repo.id })}
            onkeydown={(e) => e.key === "Enter" && void select({ kind: "files", repoId: repo.id, source: repo.id })}
          >
            <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
              ><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" /><path d="M14 3v5h5" /><path d="M9 13h6M9 17h4" /></svg
            >
            <span class="lbl">Files</span>
          </div>
        {/if}
      {/if}
    {/if}
   </div>
  {/if}
  {#if busy}<div class="busy-bar" role="status" aria-label="Git operation running"></div>{/if}
  </div>
  <CardToast repoId={repo.id} />
  {#if menu}
    {@const m = menu}
    <BranchMenu
      title={m.name}
      items={menuItems(m.name)}
      x={m.x}
      y={m.y}
      onPick={(id) => pickMenu(m.name, id)}
      onClose={() => (menu = null)}
    />
  {/if}
  {#if dockerMenu}
    {@const dm = dockerMenu}
    {#if dm.kind === "container"}
      <BranchMenu title={dm.c.display} items={containerMenuItems(dm.c)} x={dm.x} y={dm.y} onPick={(id) => void pickContainer(dm.c, id)} onClose={() => (dockerMenu = null)} />
    {:else if dm.kind === "notCreated"}
      <BranchMenu title={dm.group.project} items={notCreatedGroupMenuItems()} x={dm.x} y={dm.y} onPick={(id) => void pickNotCreated(dm.group, id)} onClose={() => (dockerMenu = null)} />
    {:else}
      <BranchMenu title={dm.project} items={groupMenuItems()} x={dm.x} y={dm.y} onPick={(id) => void pickGroup(dm.project, id)} onClose={() => (dockerMenu = null)} />
    {/if}
  {/if}
  {#if deleting}
    <DeleteBranchDialog repoId={repo.id} branch={deleting} base={rows?.base?.name ?? null} onClose={() => (deleting = null)} />
  {/if}
  {#if renaming}
    {@const old = renaming}
    <RenameBranchDialog
      repoId={repo.id}
      branch={old}
      {...renameInfo(repo.id, old, data)}
      onRenamed={(n) => void followRename(repo.id, old, n)}
      onClose={() => (renaming = null)}
    />
  {/if}
  {#if dialog}
    <SwitchDialog
      req={dialog}
      onCancel={() => (dialog = null)}
      onConfirm={(mode) => dialog && confirmSwitch(dialog, mode, ui)}
    />
  {/if}
</div>

<style>
  /* An error repo stays visible: red package icon and name (no container border). */
  .card.err-card :global(.card-h .name),
  .card.err-card :global(.card-h .pkg) {
    color: var(--red);
  }
  .last-good.dim {
    opacity: 0.5;
  }
  .card.busy {
    opacity: 0.85;
  }
  .busy-bar {
    height: 2px;
    margin-top: 6px;
    border-radius: 1px;
    background: var(--blue);
    animation: busy 1.1s ease-in-out infinite;
  }
  @keyframes busy {
    50% {
      opacity: 0.25;
    }
  }
  .newb-btn {
    display: inline-grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
  .newb-btn:hover {
    background: var(--sidebar-hover);
    color: var(--text);
  }
  :global(.row.selected) .newb-btn:hover {
    background: rgba(255, 255, 255, 0.2);
    color: #fff;
  }
  .card {
    position: relative;
    border-radius: 10px;
    cursor: grab;
    -webkit-user-select: none;
    user-select: none;
    color: var(--text);
    font-size: 13px;
    transition: background 0.15s;
  }
  /* List: no container; everything under the header is indented one level. */
  :global(.sidebar[data-sidebar-style="list"]) .body > :global(:not(.card-h):not(.busy-bar)) {
    margin-left: 18px;
  }
  /* Blocks: one soft filled block per repo, tinted when it owns the selection. */
  /* Blocks: rows start on the package-icon column. Header icon sits at 6 + 14 (chevron) + 6 = 26px, a row icon at 8px. */
  :global(.sidebar[data-sidebar-style="blocks"]) .body {
    --card-inset: 18px;
  }
  :global(.sidebar[data-sidebar-style="blocks"]) .card {
    background: var(--sidebar-block);
    padding: 3px;
  }
  :global(.sidebar[data-sidebar-style="blocks"]) .card.sel {
    background: color-mix(in srgb, var(--blue) 12%, var(--sidebar-block));
  }
  .hl {
    display: none;
  }
  :global(.sidebar[data-sidebar-style="blocks"]) .hl {
    display: block;
    height: 0.5px;
    background: var(--border);
    margin: 3px 8px;
  }
  .allb {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px calc(8px + var(--card-inset, 0px));
    min-height: 28px;
    box-sizing: border-box;
    color: var(--muted);
    border-radius: 6px;
  }
  .allb.clickable {
    cursor: pointer;
  }
  .meta {
    font-size: 12px;
    /* closes the row gap to a space, like "Agents · 3" in the section headers */
    margin-left: -3px;
  }
  .i {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
