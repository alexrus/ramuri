<script lang="ts">
  import { onMount } from "svelte";
  import EmptyDetail from "./lib/EmptyDetail.svelte";
  import FatalError from "./lib/FatalError.svelte";
  import FilesPanel from "./lib/files/FilesPanel.svelte";
  import BranchPanel from "./lib/remote/BranchPanel.svelte";
  import RepoDetails from "./lib/repo-details/RepoDetails.svelte";
  import AllBranchesModal from "./lib/all-branches/AllBranchesModal.svelte";
  import StashChangesDialog from "./lib/remote/StashChangesDialog.svelte";
  import { remoteOps } from "./lib/remote/remoteOps.svelte";
  import CloseTerminalDialog from "./lib/terminals/CloseTerminalDialog.svelte";
  import QuitDialog from "./lib/terminals/QuitDialog.svelte";
  import RemoveWorktreeDialog from "./lib/branch-view/RemoveWorktreeDialog.svelte";
  import { onMenuClose, onMenuNewTerminal } from "./lib/terminals/actions";
  import { quitRequest } from "./lib/terminals/quitRequest.svelte";
  import TerminalPanel from "./lib/terminals/TerminalPanel.svelte";
  import { disposeTerminalPool, initTerminalPool, realXterm } from "./lib/terminals/xtermPool";
  import Sidebar from "./lib/sidebar/Sidebar.svelte";
  import TwoPane from "./lib/layout/TwoPane.svelte";
import StatusBar from "./lib/layout/StatusBar.svelte";
import { initCommandStatus } from "./lib/stores/commandStatus.svelte";
  import { getFatal, on } from "./lib/ipc";
  import { initSettings, settings } from "./lib/stores/settings.svelte";
  import { initSnapshots, snapshots } from "./lib/stores/snapshots.svelte";
  import { backdropSelection, initSelection, openSettings, selection } from "./lib/stores/selection.svelte";
  import { selectionRepoId } from "./lib/stores/selection-logic";
  import SettingsApp from "./settings/SettingsApp.svelte";
  import { initUnsavedSync } from "./lib/stores/files.svelte";
  import { activity, initActivity } from "./lib/stores/activity.svelte";
  import { initGitHub } from "./lib/stores/github.svelte";
  import { initRepoStates } from "./lib/stores/repoStates.svelte";
  import { initJobs } from "./lib/stores/jobs.svelte";
  import { initTerminals } from "./lib/stores/terminals.svelte";
  import ContainerPanel from "./lib/docker/ContainerPanel.svelte";
  import AgentPanel from "./lib/agents/AgentPanel.svelte";
  import ComposeGroupDetail from "./lib/docker/ComposeGroupDetail.svelte";
  import { initContainers } from "./lib/stores/containers.svelte";
  import { initAgents, refreshHooksStatus } from "./lib/stores/agents.svelte";
  import { startDockBadge } from "./lib/agents/dockBadge.svelte";
  import { newBranch } from "./lib/sidebar/newBranchState.svelte";
  import { isNewBranchShortcut, isTyping, isTypingElsewhere, isWrapShortcut, newBranchShortcutTarget } from "./lib/sidebar/switchFlow";
  import { toggleLineWrap } from "./lib/stores/lineWrap.svelte";

  let fatal = $state<string | null>(null);
  /** Hidden home of the xterm.js instances of terminals not shown in the panel. */
  let terminalPoolEl = $state<HTMLDivElement>();

  function onKeydown(e: KeyboardEvent) {
    if (isWrapShortcut(e) && !isTyping(document.activeElement)) {
      e.preventDefault();
      toggleLineWrap();
      return;
    }
    if (!isNewBranchShortcut(e)) return;
    if (isTypingElsewhere(document.activeElement)) return;
    const sel = selection.value;
    const repoId = selectionRepoId(sel);
    const t = newBranchShortcutTarget(
      sel,
      repoId === null ? null : snapshots.get(repoId)?.data,
      repoId === null ? undefined : activity.get(repoId),
    );
    if (!t) return;
    e.preventDefault();
    newBranch.open(t.repoId, t.from);
  }

  onMount(() => {
    let destroyed = false;
    let stopDockBadge: (() => void) | null = null;
    void (async () => {
      await on("fatal-error", (e) => (fatal = e.message));
      // Before the core is ready the backend quits at once, so these never wait on init.
      await Promise.all([
        on("quit-requested", (e) => quitRequest.open(e.processes, e.unsaved)),
        on("menu-new-terminal", () => onMenuNewTerminal()),
        on("menu-open-settings", () => void openSettings().catch((e) => console.error("open settings failed", e))),
        on("menu-close", () => onMenuClose()),
      ]);
      fatal = (await getFatal()) ?? fatal;
      if (fatal) return;
      initUnsavedSync();
      await initSettings();
      await initSnapshots();
      // Terminals load before the selection: a restored terminal selection (⌘R) needs the list,
      // or it falls back to the repo. The pool starts as soon as the list is known.
      await initTerminals();
      await initContainers();
      await initAgents();
      void refreshHooksStatus().catch((e) => console.error("agent_hooks_status failed", e));
      if (!destroyed) initTerminalPool(realXterm, terminalPoolEl);
      // Activity loads alongside the repo list: sections must not render with unknown activity.
      await Promise.all([initSelection(settings.value?.ui.lastSelection ?? null), initActivity()]);
      if (!destroyed) stopDockBadge = startDockBadge();
      await Promise.all([initRepoStates(), initJobs(), initGitHub(), initCommandStatus()]);
    })();
    // Hooks can change outside the app (another tool, a hand edit): re-check on focus.
    const onFocus = () => void refreshHooksStatus().catch((e) => console.error("agent_hooks_status failed", e));
    window.addEventListener("focus", onFocus);
    return () => {
      destroyed = true;
      stopDockBadge?.();
      window.removeEventListener("focus", onFocus);
      disposeTerminalPool();
    };
  });
</script>

<svelte:window onkeydown={onKeydown} />

{#if fatal}
  <FatalError message={fatal} />
{:else}
  <div class="app-panes">
  <TwoPane>
    {#snippet sidebar()}<Sidebar />{/snippet}
    {#snippet detail()}{@const view = backdropSelection()}<div class="detail-column"><div class="detail-content">{#if view.kind === "settings"}<SettingsApp section={view.section} />{:else if selection.loaded && selection.repos.length === 0}<EmptyDetail />{:else if view.kind === "repo"}{#key view.repoId}<RepoDetails repoId={view.repoId} />{/key}{:else if view.kind === "branch"}<BranchPanel repoId={view.repoId} name={view.name} />{:else if view.kind === "terminal"}{#key view.terminalId}<TerminalPanel repoId={view.repoId} terminalId={view.terminalId} />{/key}{:else if view.kind === "container"}{#key `${view.key.project}/${view.key.service}/${view.key.number}`}<ContainerPanel repoId={view.repoId} key={view.key} />{/key}{:else if view.kind === "composeGroup"}{#key view.project}<ComposeGroupDetail repoId={view.repoId} project={view.project} />{/key}{:else if view.kind === "files"}{#key `${view.repoId}:${view.source}`}<FilesPanel repoId={view.repoId} source={view.source} />{/key}{:else if view.kind === "agent"}{#key view.sessionId}<AgentPanel repoId={view.repoId} sessionId={view.sessionId} />{/key}{/if}</div><StatusBar /></div>{/snippet}
  </TwoPane>
  </div>
  {#if selection.value.kind === "allBranches"}
    {#key selection.value.repoId}<AllBranchesModal repoId={selection.value.repoId} />{/key}
  {/if}
  <div bind:this={terminalPoolEl}></div>
  <CloseTerminalDialog />
  <QuitDialog />
  <RemoveWorktreeDialog />
  {#if remoteOps.stashDialog}
    <StashChangesDialog
      op={remoteOps.stashDialog.op}
      files={remoteOps.stashDialog.files}
      onConfirm={() => remoteOps.retryWithStash()}
      onCancel={() => remoteOps.cancelStash()}
    />
  {/if}
{/if}

<style>
  /* Grid: TwoPane's `height: 100%` resolves against a definite grid area. */
  /* The track is pinned to the window height; an `auto` row would grow with the content and
     scroll the whole window, sidebar and status bar included. */
  .app-panes {
    height: 100%;
    min-height: 0;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
  }
  /* The status bar sits only under the detail pane; the sidebar runs to the window bottom. */
  .detail-column { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  /* Same pinned grid track as .app-panes, so panels' `height: 100%` resolves above the status bar. */
  .detail-content {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
  }
</style>
