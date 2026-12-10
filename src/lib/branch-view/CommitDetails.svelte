<script lang="ts">
  import { onDestroy } from "svelte";
  import type { CommitInspector } from "../stores/commitInspector.svelte";
  import GroupHeader from "./GroupHeader.svelte";
  import { formatDate } from "./history";
  import Icon from "../ui/Icon.svelte";

  let { inspector }: { inspector: CommitInspector } = $props();

  const info = $derived(inspector.info);
  const groups = $derived(inspector.groups());
  const split = (p: string) => {
    const i = p.lastIndexOf("/");
    return i < 0 ? { name: p, dir: "" } : { name: p.slice(i + 1), dir: p.slice(0, i) };
  };
  let copyState = $state<"idle" | "copied" | "failed">("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  async function copy() {
    if (!info) return;
    try {
      await navigator.clipboard.writeText(info.sha);
      copyState = "copied";
    } catch {
      copyState = "failed";
    }
    clearTimeout(timer);
    timer = setTimeout(() => (copyState = "idle"), 1500);
  }
</script>

<div class="cd" data-testid="commit-details">
  <button class="close" aria-label="Close details" title="Close details" onclick={() => inspector.close()}><Icon name="x" /></button>
  {#if inspector.detailsError}
    <div class="err" role="alert">{inspector.detailsError}</div>
  {:else if !info}
    <div class="muted pad">Loading…</div>
  {:else}
    <div class="meta selectable">
      <span class="t">{info.subject}</span>
      {#if info.body}<span class="b">{info.body}</span>{/if}
      <span class="m">
        {info.authorName} · {formatDate(info.authorTime)} ·
        <span class="mono">{info.sha.slice(0, 7)}</span>
        <button class="copy" aria-label="Copy hash" title="Copy hash" onclick={copy}>{copyState === "copied" ? "Copied" : copyState === "failed" ? "Copy failed" : "Copy"}</button>
        {#if info.parents.length > 0}
          · {info.parents.length > 1 ? "parents" : "parent"}
          {#each info.parents as p (p)}<span class="mono"> {p.slice(0, 7)}</span>{/each}
        {/if}
      </span>
    </div>
    <div class="files">
      {#each groups as g (g.key)}
        <GroupHeader name={g.name} count={g.files.length} collapsed={g.collapsed} onToggle={() => inspector.toggleGroup(g.key, g.collapsed)} />
        {#if !g.collapsed}
          {#each g.files as f (f.path)}
            {@const cur = split(f.path)}
            <button
              class="row"
              class:on={inspector.selectedFile === f.path}
              aria-pressed={inspector.selectedFile === f.path}
              data-path={f.path}
              title={f.origPath ? `${f.origPath} → ${f.path}` : f.path}
              onclick={() => inspector.selectFile(f.path)}
            >
              <span class="st {f.status}">{f.status}</span>
              <span class="path">
                {#if f.origPath}{split(f.origPath).name} → {/if}{cur.name}
                {#if cur.dir}<span class="dir">{cur.dir}</span>{/if}
              </span>
              <span class="n">
                {#if f.binary}<span class="muted">bin</span>{:else}
                  {#if f.added > 0}<span class="add">+{f.added}</span>{/if}
                  {#if f.removed > 0}<span class="del">−{f.removed}</span>{/if}
                {/if}
              </span>
            </button>
          {/each}
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .cd { position: relative; border-right: 1px solid var(--border, #ddd); box-sizing: border-box; display: flex; flex-direction: column; min-height: 0; min-width: 0; height: 100%; }
  .close { position: absolute; top: 6px; right: 8px; border: 0; background: transparent; color: inherit; cursor: pointer; }
  /* Long bodies scroll inside the meta block so the file list stays visible. */
  .meta { padding: 14px 32px 14px 16px; border-bottom: 1px solid var(--border, #ddd); display: flex; flex-direction: column; gap: 6px; flex-shrink: 0; max-height: 40%; overflow-y: auto; box-sizing: border-box; }
  .t { font-weight: 600; }
  .b { white-space: pre-wrap; color: var(--muted, #777); font-size: 12.5px; }
  .m { font-size: 12px; color: var(--muted, #777); }
  .mono { font-family: ui-monospace, monospace; }
  .copy { border: 0; background: transparent; color: var(--blue, #2f6fed); cursor: pointer; font-size: 12px; }
  .files { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 0; }
  .row { display: flex; align-items: center; gap: 8px; width: 100%; border: 0; background: transparent; color: inherit; font: inherit; font-size: 12.5px; text-align: left; padding: 3px 12px 3px 16px; cursor: pointer; }
  .row:hover { background: var(--hover, rgba(128, 128, 128, 0.1)); }
  .row.on { background: var(--selected, rgba(128, 128, 128, 0.2)); }
  /* Same status colors as FileRow in the Changes tab. */
  .st { width: 12px; flex-shrink: 0; text-align: center; font-weight: 600; font-family: ui-monospace, monospace; font-size: 11px; }
  .st.M, .st.T, .st.R { color: var(--amber, #b7791f); }
  .st.A { color: var(--green, #2f855a); }
  .st.D, .st.C, .st.U { color: var(--red, #c0392b); }
  .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dir { margin-left: 6px; color: var(--muted, #777); font-size: 11.5px; }
  .n { flex-shrink: 0; display: inline-flex; gap: 6px; font-size: 11.5px; }
  .add { color: var(--green, #2a9d4a); } .del { color: var(--red, #c0392b); }
  .muted { color: var(--muted, #777); } .pad { padding: 16px; }
  .err { padding: 12px 16px; color: var(--danger, #c0392b); font-size: 12px; }
</style>
