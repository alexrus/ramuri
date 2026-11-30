<script lang="ts" module>
  export const ROW_HEIGHT = 28;
  export const LANE_WIDTH = 14;
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import type { GraphCommit } from "../generated/GraphCommit";
  import { relativeTime } from "../branch-view/history";
  import type { LaneRow } from "./lanes";
  import { laneColor, type Pill } from "./logic";
  import RefPill from "./RefPill.svelte";

  let {
    row,
    commit,
    pills = [],
    unpushed = false,
    selected = false,
    dimmed = false,
    compact = false,
    graphWidth,
    columns,
    now,
    check,
    prFor,
    onSelect,
  }: {
    row: LaneRow;
    commit: GraphCommit | undefined;
    pills?: Pill[];
    unpushed?: boolean;
    selected?: boolean;
    dimmed?: boolean;
    compact?: boolean;
    /** SVG slice width: `laneCount × 14 + 14`. */
    graphWidth: number;
    /** `grid-template-columns`, shared with the column header. */
    columns: string;
    now: number;
    check?: Snippet<[string]>;
    prFor?: (branch: string) => number | null;
    onSelect: () => void;
  } = $props();

  const X = (i: number) => LANE_WIDTH + i * LANE_WIDTH;
  const MID = ROW_HEIGHT / 2;

  /** Straight when vertical, else a cubic Bézier with both control points at mid height (as the mock). */
  function seg(x1: number, y1: number, x2: number, y2: number): string {
    if (x1 === x2) return `M${x1},${y1} L${x2},${y2}`;
    const my = (y1 + y2) / 2;
    return `M${x1},${y1} C${x1},${my} ${x2},${my} ${x2},${y2}`;
  }

  /** Line segments of this row's slice: top edge → node / bottom edge, node → parents' slots. */
  const lines = $derived.by(() => {
    const out: { d: string; color: string }[] = [];
    const r = row;
    r.before.forEach((id, j) => {
      if (id === null) return;
      if (id === r.sha) {
        out.push({ d: seg(X(j), 0, X(r.lane), MID), color: laneColor(j) });
      } else {
        // pass-through: a slot keeps its index between rows (two slots may wait for one parent)
        const k = r.after[j] === id ? j : r.after.indexOf(id);
        out.push({ d: seg(X(j), 0, X(k < 0 ? j : k), ROW_HEIGHT), color: laneColor(j) });
      }
    });
    r.parents.forEach((p, n) => {
      // first parent continues in the node's lane; others go to the slot that waits for them
      const k = n === 0 ? r.lane : r.after.indexOf(p);
      if (k < 0) return;
      out.push({ d: seg(X(r.lane), MID, X(k), ROW_HEIGHT), color: laneColor(n === 0 ? r.lane : k) });
    });
    return out;
  });

  const color = $derived(laneColor(row.lane));
  const node = $derived(unpushed ? "unpushed" : row.parents.length > 1 ? "merge" : "normal");

  const initials = (name: string) =>
    name
      .split(/\s+/)
      .filter(Boolean)
      .slice(0, 2)
      .map((w) => w[0]!.toUpperCase())
      .join("") || "?";
  function avatarColor(name: string): string {
    let h = 0;
    for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
    return laneColor(h);
  }

  /** Branch a pill names, for its PR: remotes drop `<remote>/`; tags and a detached HEAD have none. */
  function branchOf(p: Pill): string | null {
    if (p.kind === "tag" || (p.kind === "head" && p.name === "HEAD")) return null;
    if (p.kind === "remote") {
      const i = p.name.indexOf("/");
      return i < 0 ? p.name : p.name.slice(i + 1);
    }
    return p.name;
  }

  /** Pills with the PR number to show after each; one PR pill per row. */
  const shown = $derived.by(() => {
    const seen = new Set<number>();
    return pills.map((p) => {
      const b = prFor ? branchOf(p) : null;
      let pr = b === null ? null : (prFor?.(b) ?? null);
      if (pr !== null) {
        if (seen.has(pr)) pr = null;
        else seen.add(pr);
      }
      return { p, pr };
    });
  });
</script>

<div
  class="row"
  class:selected
  class:dim={dimmed}
  class:compact
  style:grid-template-columns={columns}
  data-sha={row.sha}
  role="button"
  tabindex="0"
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onSelect())}
>
  <svg class="graph" width={graphWidth} height={ROW_HEIGHT} aria-hidden="true">
    {#each lines as l, i (i)}
      <path d={l.d} stroke={l.color} stroke-width="2" fill="none" />
    {/each}
    {#if node === "unpushed"}
      <circle cx={X(row.lane)} cy={MID} r="4.5" fill="var(--window)" stroke={color} stroke-width="2" />
    {:else if node === "merge"}
      <circle cx={X(row.lane)} cy={MID} r="5" fill="var(--window)" stroke={color} stroke-width="2" />
      <circle cx={X(row.lane)} cy={MID} r="2" fill={color} />
    {:else}
      <circle cx={X(row.lane)} cy={MID} r="4.5" fill={color} stroke="var(--window)" stroke-width="1.5" />
    {/if}
  </svg>
  <span class="msg">
    {#each shown as { p, pr }, i (i)}
      <RefPill kind={p.kind} name={p.name} sync={p.sync} emphasized={p.emphasized} />
      {#if pr !== null}<RefPill kind="pr" name={`#${pr} open`} />{/if}
    {/each}
    <span class="t" title={commit?.subject}>{commit?.subject ?? ""}</span>
    {#if unpushed}<span class="local">↑ not pushed</span>{/if}
  </span>
  {#if !compact}
    <span class="who">
      {#if commit}
        <span class="av" style:background={avatarColor(commit.authorName)}>{initials(commit.authorName)}</span>
        <span class="name">{commit.authorName}</span>
      {/if}
    </span>
  {/if}
  <span class="when">{commit ? relativeTime(commit.authorTime, now) : ""}</span>
  <span class="sha mono">
    {#if check}{@render check(row.sha)}{:else}<span class="ci none"></span>{/if}
    {row.sha.slice(0, 7)}
  </span>
</div>

<style>
  .row { display: grid; align-items: center; column-gap: 8px; height: 100%; padding-right: 12px; box-sizing: border-box; cursor: default; font-size: 13px; }
  .row:hover { background: var(--card-hover, rgba(128, 128, 128, 0.1)); }
  .row.selected { background: var(--selected, rgba(128, 128, 128, 0.2)); }
  .row.dim { opacity: 0.32; }
  .graph { display: block; overflow: visible; }
  .msg { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .t { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .local { flex: none; color: var(--orange); font-size: 11px; font-weight: 600; white-space: nowrap; }
  .who { display: flex; align-items: center; gap: 6px; min-width: 0; color: var(--muted); font-size: 12px; white-space: nowrap; }
  .name { overflow: hidden; text-overflow: ellipsis; }
  .av { width: 18px; height: 18px; border-radius: 50%; display: inline-grid; place-items: center; flex: none; font-size: 9px; font-weight: 700; color: #fff; }
  .when { color: var(--muted); font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sha { display: flex; align-items: center; gap: 5px; color: var(--muted); font-size: 11.5px; white-space: nowrap; }
  .ci { width: 7px; height: 7px; border-radius: 50%; flex: none; }
  .ci.none { background: transparent; border: 1px solid var(--border-strong); }
  .mono { font-family: "SF Mono", ui-monospace, Menlo, monospace; }
</style>
