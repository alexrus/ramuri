<script lang="ts">
  import type { Snippet } from "svelte";
  import type { WorktreeFile } from "../generated/WorktreeFile";
  import { rowLetter, type Side } from "./changes";

  let {
    file,
    side,
    selected,
    onSelect,
    onCheck,
    onMenu,
    conflictRowActions,
  }: {
    file: WorktreeFile;
    side: Side;
    selected: boolean;
    onSelect: () => void;
    onCheck: () => void;
    onMenu: (e: MouseEvent) => void;
    conflictRowActions?: Snippet<[WorktreeFile]>;
  } = $props();

  const letter = $derived(rowLetter(file, side));
  const split = (p: string) => {
    const i = p.lastIndexOf("/");
    return i < 0 ? { name: p, dir: "" } : { name: p.slice(i + 1), dir: p.slice(0, i) };
  };
  const cur = $derived(split(file.path));
  const old = $derived(file.origPath ? split(file.origPath).name : null);
  const lines = $derived(side === "changes" ? file.unstagedLines : file.stagedLines);
  const verb = $derived(side === "changes" ? "Stage" : "Unstage");
</script>

<div
  class="file"
  class:selected
  role="option"
  tabindex="-1"
  aria-selected={selected}
  data-path={file.path}
  title={file.origPath ? `${file.origPath} → ${file.path}` : file.path}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
  oncontextmenu={(e) => {
    e.preventDefault();
    onMenu(e);
  }}
>
  <input
    type="checkbox"
    aria-label="{verb} {file.path}"
    checked={side === "staged"}
    onclick={(e) => {
      // the row moves lists when the next snapshot lands; never flip the box by hand
      e.preventDefault();
      e.stopPropagation();
      onCheck();
    }}
  />
  <span class="st {letter}">{letter}</span>
  <span class="path">
    {#if old}{old} → {/if}{cur.name}
    {#if cur.dir}<span class="dir">{cur.dir}</span>{/if}
  </span>
  {#if file.conflicted && conflictRowActions}
    <span class="acts">{@render conflictRowActions(file)}</span>
  {/if}
  {#if !file.binary && lines}
    <span class="n">
      {#if lines.added > 0}<span class="add">+{lines.added}</span>{/if}
      {#if lines.removed > 0}<span class="del">&minus;{lines.removed}</span>{/if}
    </span>
  {/if}
</div>

<style>
  .file {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 10px 2px 14px;
    font-size: 12px;
    cursor: default;
    white-space: nowrap;
  }
  .file:hover { background: var(--card-hover, rgba(128, 128, 128, 0.1)); }
  .file.selected { background: var(--selected, rgba(128, 128, 128, 0.2)); }
  input { margin: 0; }
  .st { width: 12px; text-align: center; font-weight: 600; font-family: ui-monospace, monospace; font-size: 11px; }
  .st.M, .st.T, .st.R { color: var(--amber, #b7791f); }
  .st.A { color: var(--green, #2f855a); }
  .st.D, .st.C, .st.U { color: var(--red, #c0392b); }
  .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .dir { color: var(--muted, #888); margin-left: 4px; }
  .n { display: flex; gap: 4px; font-family: ui-monospace, monospace; font-size: 11px; }
  .add { color: var(--green, #2f855a); }
  .del { color: var(--red, #c0392b); }
</style>
