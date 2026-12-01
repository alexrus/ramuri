<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "../ui/Icon.svelte";
  import VirtualList from "../diff/VirtualList.svelte";
  import { openGithubUrl } from "../ipc";
  import { ago } from "../remote/errorText";
  import { clock, startClock } from "../ui/clock.svelte";
  import type { Row, Section, ViewGroup } from "./rows";

  export type SortKey = "name" | "lastCommit" | "author";
  export type Sort = { key: SortKey; dir: "asc" | "desc" };
  export type Item =
    | { kind: "group"; group: ViewGroup["group"]; count: number }
    | { kind: "row"; row: Row; match: [number, number] | null };

  let {
    items,
    authors,
    sort,
    authorsLoading = false,
    authorsFailed = false,
    onRetryAuthors,
    onSort,
    onRange,
    actions,
    onOpen,
    onMenu,
  }: {
    items: Item[];
    authors: Record<string, string>;
    sort: Sort;
    /** Author sort waits for every author: the Author header says so. */
    authorsLoading?: boolean;
    /** Some author chunks failed: the Author header offers Retry. */
    authorsFailed?: boolean;
    onRetryAuthors?: () => void;
    onSort: (key: SortKey) => void;
    onRange: (start: number, end: number) => void;
    /** Row action cell (Switch / Delete / Checkout). */
    actions?: Snippet<[Row]>;
    /** Double click on a row. */
    onOpen?: (row: Row) => void;
    /** Right click on a row. */
    onMenu?: (row: Row, e: MouseEvent) => void;
  } = $props();

  const now = $derived(clock.now.getTime());
  $effect(() => startClock());
  const GROUP_TITLE: Record<Section, string> = { synced: "Synced", local: "Local only", remote: "Remote only" };
  const SORT_LABEL: [SortKey, string][] = [
    ["name", "Name"],
    ["lastCommit", "Last commit"],
    ["author", "Author"],
  ];
  const mark = (k: SortKey) => (sort.key === k ? (sort.dir === "desc" ? " ▾" : " ▴") : "");

  type Piece = { text: string; hit: boolean; muted: boolean };
  /** Splits the full name at the remote prefix and the filter match so both can be styled. */
  function pieces(row: Row, match: [number, number] | null): Piece[] {
    const full = row.fullName;
    const prefix = row.remote === null ? 0 : row.remote.length + 1;
    const cuts = new Set([0, full.length, prefix]);
    if (match) {
      cuts.add(match[0]);
      cuts.add(match[1]);
    }
    const sorted = [...cuts].filter((c) => c >= 0 && c <= full.length).sort((a, b) => a - b);
    const out: Piece[] = [];
    for (let i = 0; i + 1 < sorted.length; i++) {
      const [a, b] = [sorted[i], sorted[i + 1]];
      out.push({
        text: full.slice(a, b),
        hit: match !== null && a >= match[0] && b <= match[1],
        muted: a < prefix,
      });
    }
    return out;
  }

  function upDown(row: Row): string {
    if (row.group === "remote" || !row.upstream) return "";
    const { ahead, behind } = row.upstream;
    return [ahead > 0 ? `↑${ahead}` : "", behind > 0 ? `↓${behind}` : ""].filter(Boolean).join(" ");
  }

  // Base mirrors the sidebar: green house, blue when it is the checked-out branch.
  const tone = (row: Row) => (row.isHead ? "blue" : row.isBase ? "passed" : (row.checks ?? "none"));

  // A classic (non-overlay) scrollbar narrows only the body; pad the header by the same width.
  let body: HTMLElement | undefined = $state();
  let gutter = $state(0);
  $effect(() => {
    const el = body?.firstElementChild as HTMLElement | null | undefined;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => (gutter = el.offsetWidth - el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  });
  const pillText = (p: NonNullable<Row["pr"]>) => `#${p.number} ${p.kind}`;
  const pillColor = { open: "green", draft: "", merged: "purple" } as const;
</script>

<div class="table">
  <div class="tr th" style:padding-right="{8 + gutter}px">
    <span></span>
    {#each SORT_LABEL as [key, label] (key)}
      {#if key === "author"}
        <span class="hcell">
          <button class="sortbtn" class:sorted={sort.key === key} onclick={() => onSort(key)}>{label}{mark(key)}</button>
          {#if authorsLoading}<span class="faint">Loading…</span>
          {:else if authorsFailed}<button class="retry" title="Load the authors that failed" onclick={() => onRetryAuthors?.()}>Retry</button>{/if}
        </span>
      {:else}
        <button class="sortbtn" class:sorted={sort.key === key} onclick={() => onSort(key)}>{label}{mark(key)}</button>
      {/if}
    {/each}
    <span>↑↓</span>
    <span>Pull request</span>
    <span></span>
  </div>
  <div class="body" bind:this={body}>
    <VirtualList count={items.length} rowHeight={32} overscan={8} {onRange}>
      {#snippet row(i)}
        {@const it = items[i]}
        {#if it?.kind === "group"}
          <div class="grp" data-group={it.group}>{GROUP_TITLE[it.group]} · {it.count}</div>
        {:else if it}
          {@const r = it.row}
          <div class="tr data" class:cur={r.isHead} data-row-key={r.key} role="row" tabindex="-1" ondblclick={() => onOpen?.(r)} oncontextmenu={(e) => onMenu?.(r, e)}>
            {#if r.isBase}
              <svg class="i b-ico {tone(r)}" data-icon="base" viewBox="0 0 24 24" aria-hidden="true"
                ><path d="M3 10.5 12 3l9 7.5" /><path d="M5 9.5V21h14V9.5" /><path d="M10 21v-6h4v6" /></svg
              >
            {:else}
              <svg class="i b-ico {tone(r)}" data-icon="branch" viewBox="0 0 24 24" aria-hidden="true"
                ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
              >
            {/if}
            <span class="nm">
              <span class="lbl" title={r.fullName}
                >{#each pieces(r, it.match) as p, k (k)}{#if p.hit}<mark class:remote-name={p.muted}>{p.text}</mark>{:else}<span class:remote-name={p.muted}>{p.text}</span>{/if}{/each}</span
              >
              {#if r.isBase}<span class="badge">base</span>{/if}
              {#if r.isHead}<span class="badge">checked out</span>{/if}
              {#if r.worktree}<span class="wtag" title="Checked out in worktree {r.worktree}">worktree</span>{/if}
            </span>
            <span class="c" title={Number.isNaN(Date.parse(r.tipTime)) ? undefined : new Date(r.tipTime).toLocaleString()}>{ago(r.tipTime, now)}</span>
            <span class="c" data-cell="author">
              {#if authors[r.tipSha] !== undefined}{authors[r.tipSha]}{:else}<span class="skeleton"></span>{/if}
            </span>
            <span class="c" data-cell="updown">
              {#if r.group === "local" && !r.upstream}<span class="faint">no upstream</span>{:else}{upDown(r)}{/if}
            </span>
            <span class="c" data-cell="pr">
              {#if r.pr}
                {@const p = r.pr}
                <button class="pill {pillColor[p.kind]}" title="Open pull request on GitHub" onclick={() => void openGithubUrl(p.url)}><Icon name="pr" />{pillText(p)}</button>
              {:else}<span class="faint">—</span>{/if}
            </span>
            <span class="acts" data-slot="row-actions">{@render actions?.(r)}</span>
          </div>
        {/if}
      {/snippet}
    </VirtualList>
  </div>
</div>

<style>
  .wtag { font-size: 10.5px; padding: 1px 6px; border-radius: 4px; color: var(--wt); background: var(--wt-bg); border: 1px solid color-mix(in srgb, var(--wt) 35%, transparent); white-space: nowrap; }
  .table { flex: 1; min-height: 0; display: flex; flex-direction: column; padding: 0 8px; }
  .body { flex: 1; min-height: 0; }
  .tr { display: grid; grid-template-columns: 18px minmax(0, 1fr) 110px 110px 90px 120px 140px; gap: 10px; align-items: center; padding: 0 8px; border-radius: 6px; height: 32px; box-sizing: border-box; }
  .tr.th { color: var(--muted); font-size: 11.5px; height: 30px; }
  .sortbtn { all: unset; cursor: pointer; white-space: nowrap; }
  .sortbtn.sorted { color: var(--text); }
  .hcell { display: flex; gap: 6px; align-items: baseline; min-width: 0; white-space: nowrap; overflow: hidden; }
  .retry { all: unset; cursor: pointer; color: var(--blue); }
  .retry:hover { text-decoration: underline; }
  .tr.data:hover { background: var(--card-hover); }
  .nm { display: flex; gap: 6px; align-items: center; min-width: 0; }
  .lbl { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tr.cur .lbl { font-weight: 600; }
  .c { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .faint { color: var(--faint); }
  .remote-name { color: var(--muted); }
  mark { background: color-mix(in srgb, var(--yellow) 30%, transparent); color: inherit; border-radius: 2px; }
  .acts { display: flex; gap: 6px; justify-content: flex-end; opacity: 0; }
  .tr.data:hover .acts, .tr.data:focus-within .acts { opacity: 1; }
  .grp { display: flex; align-items: center; height: 32px; padding: 8px 8px 0; box-sizing: border-box; font-size: 10.5px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .badge { font-size: 10.5px; font-weight: 500; padding: 1px 6px; border-radius: 4px; background: var(--badge); color: var(--muted); border: 1px solid var(--border); flex: none; }
  .skeleton { display: inline-block; width: 70px; height: 8px; border-radius: 4px; background: var(--badge); }
  .pill { all: unset; font-size: 11px; display: inline-flex; align-items: center; gap: 4px; padding: 1px 7px; border-radius: 10px; border: 1px solid var(--border); color: var(--muted); cursor: pointer; white-space: nowrap; }
  .pill.green { color: var(--green); border-color: currentColor; }
  .pill.purple { color: #8250df; border-color: currentColor; }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .b-ico.blue { color: var(--blue); }
  .b-ico.passed { color: var(--green); }
  .b-ico.failed { color: var(--red); }
  .b-ico.running { color: var(--yellow); animation: pulse 1.4s ease-in-out infinite; }
  .b-ico.none { color: var(--faint); }
  @keyframes pulse { 50% { opacity: 0.35; } }
</style>
