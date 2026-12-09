<script lang="ts">
  import { onMount } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import { openInEditor } from "../ipc";
  import { relativeTime } from "../branch-view/history";
  import { clock } from "../ui/clock.svelte";
  import { select, selection } from "../stores/selection.svelte";
  import { fileSources, headName } from "../stores/selection-logic";
  import { snapshots } from "../stores/snapshots.svelte";
  import { clearQueuedChangesFile, queueChangesFile } from "../stores/branchView.svelte";
  import {
    activate,
    buffer,
    closeFiles,
    edit,
    filesView,
    keepMine,
    openFiles,
    openPreview,
    pin,
    reload,
    save,
    setFilter,
    toggleFolder,
  } from "../stores/files.svelte";
  import { buildTree, lineSeparator } from "./logic";
  import CodeEditor from "./CodeEditor.svelte";
  import FileTabs from "./FileTabs.svelte";
  import { closeTabAsking } from "./guard";
  import FileTree from "./FileTree.svelte";
  import QuickOpen from "./QuickOpen.svelte";
  import SourcePicker from "./SourcePicker.svelte";

  let { repoId, source }: { repoId: RepoId; source: RepoId } = $props();

  onMount(() => {
    openFiles(repoId, source);
    return closeFiles;
  });

  const sources = $derived(fileSources(repoId, selection.repos));
  const card = $derived(selection.repos.find((r) => r.id === repoId));
  const root = $derived(selection.repos.find((r) => r.id === source)?.root ?? "");
  const changedOnly = $derived(filesView.filter === "changed");
  const tree = $derived(buildTree(filesView.paths, filesView.letters, changedOnly));
  const active = $derived(filesView.active);
  const view = $derived(filesView.view);
  const letter = $derived(active ? filesView.letters.get(active) : undefined);
  const dirty = $derived(active !== null && filesView.dirtyPaths.has(active));
  const content = $derived(view?.content);
  const loaded = $derived(content?.kind === "text" ? content.text : null);
  const changedLines = $derived(view?.marks.reduce((n, m) => n + m.count, 0) ?? 0);
  const commit = $derived(filesView.lastCommit);
  const unsupported: Record<string, string> = {
    binary: "Binary file",
    tooLarge: "File too large to edit",
    notUtf8: "Not UTF-8 text",
  };

  let quick = $state(false);

  async function showDiff(path: string) {
    const head = snapshots.get(source)?.data?.head;
    const name = head ? headName(head) : "HEAD";
    queueChangesFile(source, name, path, filesView.unstaged.has(path) ? "changes" : "staged");
    if (!(await select({ kind: "branch", repoId: source, name }))) clearQueuedChangesFile();
  }

  function onKey(e: KeyboardEvent) {
    // ⌘ only, as the app's other shortcuts: Ctrl-P / Ctrl-S stay with the editor (Emacs keys on macOS)
    if (!e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const k = e.key.toLowerCase();
    if (k === "p") {
      e.preventDefault();
      quick = true;
    } else if (k === "s" && !e.defaultPrevented) {
      // the editor's own Mod-s already saved and prevented default
      e.preventDefault();
      if (active && dirty) void save(active);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="files-panel">
  <header>
    <span class="title">{card?.name ?? ""} / Files</span>
    <SourcePicker {source} {sources} onPick={(id) => void select({ kind: "files", repoId, source: id })} />
    <span class="root" title={root}>{root}</span>
    <span class="sp"></span>
    <button class="go" onclick={() => (quick = true)}>Go to file <kbd>⌘P</kbd></button>
  </header>
  <div class="body">
    <div class="side">
      <div class="chips">
        <button class="chip" class:on={!changedOnly} onclick={() => setFilter("all")}>All · {filesView.paths.length}</button>
        <button class="chip" class:on={changedOnly} onclick={() => setFilter("changed")}>Changed · {filesView.changedCount}</button>
      </div>
      <FileTree
        nodes={tree}
        expanded={filesView.expanded}
        expandAll={changedOnly}
        {active}
        onToggle={toggleFolder}
        onOpen={openPreview}
        onPin={pin}
      />
    </div>
    <div class="content">
      <FileTabs
        tabs={filesView.tabs}
        preview={filesView.preview}
        {active}
        letters={filesView.letters}
        dirty={filesView.dirtyPaths}
        conflicts={filesView.conflictPaths}
        onActivate={activate}
        onPin={pin}
        onClose={(p) => void closeTabAsking(p)}
      />
      {#if filesView.error}<div class="error">{filesView.error}</div>{/if}
      {#if active}
        <div class="crumbs">
          {#each active.split("/") as seg, i (i)}
            {#if i > 0}<span class="sep">/</span>{/if}
            <span class:last={i === active.split("/").length - 1}>{seg}</span>
          {/each}
          <span class="acts">
            {#if dirty}<button class="act" onclick={() => void save(active)}>Save</button>{/if}
            {#if letter}<button class="act" onclick={() => void showDiff(active)}>Diff</button>{/if}
            <button class="act" onclick={() => void openInEditor(source, active)}>Open in editor</button>
          </span>
        </div>
        {#if filesView.conflict}
          <div class="banner">
            <span>Changed on disk</span>
            <button class="act" onclick={() => reload(active)}>Reload</button>
            <button class="act" onclick={() => keepMine(active)}>Keep mine</button>
          </div>
        {/if}
        <!-- stays mounted across tabs: its per-path states hold the undo history -->
        <div class="ed" class:hidden={loaded === null}>
          <CodeEditor
            path={active}
            text={loaded === null ? null : (buffer(active) ?? loaded)}
            separator={lineSeparator(loaded ?? "")}
            marks={loaded === null || dirty ? [] : view!.marks}
            onChange={(t) => edit(active, t)}
            onSave={() => void save(active)}
          />
        </div>
        {#if content?.kind === "missing"}
          <div class="empty">Deleted on disk</div>
        {:else if content && content.kind !== "text"}
          <div class="empty">
            <span>{unsupported[content.kind]}</span>
            <button class="act" onclick={() => void openInEditor(source, active)}>Open in editor</button>
          </div>
        {:else if !content}
          <div class="empty"></div>
        {/if}
        {#if view && (changedLines > 0 || commit)}
          <div class="foot">
            {#if changedLines > 0}<span><span class="dotm"></span>Modified · {changedLines} lines</span>{/if}
            {#if commit}
              <span>
                Last commit: <b>{commit.sha}</b> “{commit.subject}” · {commit.author} ·
                {relativeTime(Math.floor(Date.parse(commit.time) / 1000), Math.floor(clock.now.getTime() / 1000))}
              </span>
            {/if}
          </div>
        {/if}
      {:else}
        <div class="empty">{filesView.loading ? "" : "Select a file"}</div>
      {/if}
    </div>
  </div>
  {#if quick}
    <QuickOpen
      paths={filesView.paths}
      letters={filesView.letters}
      onPick={(p) => {
        quick = false;
        pin(p);
      }}
      onClose={() => (quick = false)}
    />
  {/if}
</div>

<style>
  .files-panel { position: relative; display: flex; flex-direction: column; height: 100%; min-width: 0; }
  header { flex: none; display: flex; align-items: center; gap: 10px; height: 44px; padding: 0 14px; border-bottom: 1px solid var(--border); min-width: 0; }
  .title { font-weight: 600; font-size: 14px; white-space: nowrap; }
  .root { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .sp { flex: 1; }
  .go { border: 1px solid var(--border); background: var(--card); color: var(--faint); border-radius: 6px; padding: 4px 9px; width: 180px; font: inherit; font-size: 12px; display: flex; gap: 6px; align-items: center; cursor: pointer; flex: none; }
  .go kbd { margin-left: auto; font: 11px ui-monospace, monospace; border: 1px solid var(--border); border-radius: 4px; padding: 0 4px; }
  .body { flex: 1; display: flex; min-height: 0; }
  .side { width: 280px; flex: none; display: flex; flex-direction: column; border-right: 1px solid var(--border); min-height: 0; }
  .chips { display: flex; gap: 4px; padding: 8px 8px 6px; border-bottom: 1px solid var(--border); }
  .chip { border: 0; font: inherit; font-size: 11.5px; padding: 2px 8px; border-radius: 10px; background: var(--badge); color: var(--muted); cursor: pointer; }
  .chip.on { background: var(--blue-bg); color: var(--blue); font-weight: 600; }
  .content { flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .crumbs { flex: none; height: 30px; border-bottom: 1px solid var(--border); display: flex; align-items: center; gap: 5px; padding: 0 12px; color: var(--muted); font-size: 12px; white-space: nowrap; }
  .crumbs .last { color: var(--text); font-weight: 600; }
  .sep { color: var(--faint); }
  .acts { margin-left: auto; display: flex; gap: 6px; }
  .act { border: 0; background: none; color: var(--muted); font: inherit; font-size: 12px; padding: 2px 6px; border-radius: 4px; cursor: pointer; }
  .act:hover { color: var(--text); background: var(--card-hover); }
  .banner { flex: none; display: flex; align-items: center; gap: 8px; padding: 6px 12px; background: var(--orange-bg); color: var(--orange); font-size: 12px; font-weight: 600; border-bottom: 1px solid var(--border); }
  .banner span { margin-right: auto; }
  .banner .act { color: var(--text); font-weight: 400; }
  .error { flex: none; padding: 6px 12px; color: var(--red); font-size: 12px; border-bottom: 1px solid var(--border); }
  .ed { flex: 1; display: flex; min-height: 0; }
  .ed.hidden { display: none; }
  .empty { flex: 1; display: flex; flex-direction: column; gap: 8px; align-items: center; justify-content: center; color: var(--faint); }
  .foot { flex: none; height: 26px; border-top: 1px solid var(--border); display: flex; align-items: center; gap: 16px; padding: 0 12px; font-size: 11.5px; color: var(--muted); white-space: nowrap; overflow: hidden; }
  .foot b { color: var(--text); font-family: ui-monospace, monospace; font-weight: 600; }
  .dotm { display: inline-block; width: 7px; height: 7px; border-radius: 50%; background: var(--blue); margin-right: 6px; }
  /* status letters: same colours as the Changes tab rows */
  .files-panel :global(.st) { font: 600 11px ui-monospace, monospace; }
  .files-panel :global(.st.M), .files-panel :global(.st.T), .files-panel :global(.st.R) { color: var(--amber, #b7791f); }
  .files-panel :global(.st.A) { color: var(--green, #2f855a); }
  .files-panel :global(.st.D), .files-panel :global(.st.C), .files-panel :global(.st.U) { color: var(--red, #c0392b); }
</style>
