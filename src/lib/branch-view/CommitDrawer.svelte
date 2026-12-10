<script lang="ts">
  import type { CommitInspector } from "../stores/commitInspector.svelte";
  import type { DetailsPosition } from "../generated/DetailsPosition";
  import ResizeHandle from "../layout/ResizeHandle.svelte";
  import ResizableSplit from "../layout/ResizableSplit.svelte";
  import { MIN_DETAILS_WIDTH, type ListWidth } from "../layout/listWidth.svelte";
  import { drawerBottom, drawerPx, drawerRight, MIN_DRAWER_HEIGHT } from "../layout/drawerSize.svelte";
  import CommitDetails from "./CommitDetails.svelte";
  import CommitDiff from "./CommitDiff.svelte";
  import Icon from "../ui/Icon.svelte";
  import { avatarColor, initials } from "../ui/avatar";

  // Overlay for the selected commit, absolutely positioned inside a `position: relative` tab body.
  // The backdrop only dims: it lets clicks and scrolls through, so the list underneath stays usable.
  let {
    inspector,
    position,
    detailsWidth,
    onsize,
    onstep,
    hasPrev,
    hasNext,
    onclose,
  }: {
    inspector: CommitInspector;
    position: DetailsPosition;
    /** Width of the inner details | diff split. */
    detailsWidth: ListWidth;
    /** Reports the shown size in px (0 while closed), e.g. for the list end inset. */
    onsize?: (px: number) => void;
    /** Header ↑ / ↓: the previous (-1) or next (1) commit, as the arrow keys. */
    onstep: (dir: -1 | 1) => void;
    hasPrev: boolean;
    hasNext: boolean;
    /** Header ×: the tab's close path (Esc). */
    onclose: () => void;
  } = $props();

  const open = $derived(inspector.selectedCommit !== null);
  const right = $derived(position === "right");
  const fraction = $derived(right ? drawerRight : drawerBottom);
  // Null while the selected commit loads: the header then shows the selected hash alone.
  const info = $derived(inspector.info);
  const min = $derived(right ? detailsWidth.min + MIN_DETAILS_WIDTH : MIN_DRAWER_HEIGHT);

  let el = $state<HTMLElement | null>(null);
  let container = $state(0);
  // Set only while dragging.
  let live = $state<number | null>(null);
  let resizing = $state(false);

  // Closed mid-drag: the handle is gone before pointerup, so drop the drag state for the next open.
  $effect(() => {
    if (open) return;
    live = null;
    resizing = false;
  });

  const size = (node: HTMLElement) => (right ? node.clientWidth : node.clientHeight);

  // The tab body is the drawer's parent; observe it so sidebar drags and window resizes re-clamp.
  $effect(() => {
    const parent = el?.parentElement;
    if (!parent) return;
    const measure = () => (container = size(parent));
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(parent);
    return () => ro.disconnect();
  });

  // Display-time clamp only: a smaller container never overwrites the stored fraction.
  const shown = $derived(live ?? drawerPx(fraction.value, container, min));
  const clampLive = (px: number) => {
    const c = el?.parentElement ? size(el.parentElement) : 0;
    return drawerPx(c > 0 ? px / c : 0, c, min);
  };

  $effect(() => {
    onsize?.(open ? shown : 0);
  });

  function end(px: number, changed: boolean) {
    // A click without movement must not store the (possibly container-clamped) display size.
    if (changed && container > 0) fraction.value = px / container;
    live = null;
  }
</script>

{#if open}
  <div class="backdrop" data-testid="drawer-backdrop"></div>
  <aside
    class="drawer {position}"
    class:resizing
    bind:this={el}
    style:width={right ? `${shown}px` : undefined}
    style:height={right ? undefined : `${shown}px`}
    data-testid="commit-drawer"
  >
    <ResizeHandle
      axis={right ? "x" : "y"}
      reverse
      label="Resize commit drawer"
      width={shown}
      clamp={clampLive}
      bind:resizing
      onmove={(px) => (live = px)}
      onend={end}
      onreset={() => (fraction.value = fraction.default)}
    />
    <div class="hd" data-testid="drawer-header">
      <span class="av" title={info?.authorName} style:background={info ? avatarColor(info.authorName) : undefined}>{info ? initials(info.authorName) : ""}</span>
      <b class="s selectable">{info?.subject ?? ""}</b>
      <span class="h mono selectable">{inspector.selectedCommit?.slice(0, 7)}</span>
      <button class="step" aria-label="Previous commit" title="Previous commit" disabled={!hasPrev} onclick={() => onstep(-1)}><Icon name="up" /></button>
      <button class="step" aria-label="Next commit" title="Next commit" disabled={!hasNext} onclick={() => onstep(1)}><Icon name="down" /></button>
      <button class="close" aria-label="Close details" title="Close details" onclick={onclose}><Icon name="x" /></button>
    </div>
    <div class="split">
      <ResizableSplit width={detailsWidth} label="Resize commit details" testid="drawer-detail-body">
        {#snippet list()}
          <CommitDetails {inspector} />
        {/snippet}
        {#snippet detail()}
          <CommitDiff {inspector} />
        {/snippet}
      </ResizableSplit>
    </div>
  </aside>
{/if}

<style>
  /* Dims the list only: below the drawer, and clicks / wheel go through to the rows. */
  .backdrop { position: absolute; inset: 0; z-index: 4; background: rgba(0, 0, 0, 0.25); pointer-events: none; animation: fade 180ms ease-out; }
  .drawer { position: absolute; z-index: 5; background: var(--bg, #fff); min-width: 0; min-height: 0; display: flex; flex-direction: column; }
  .drawer.right { top: 0; right: 0; bottom: 0; border-left: 1px solid var(--border, #ddd); box-shadow: -10px 0 40px rgba(0, 0, 0, 0.25); animation: slide-right 180ms ease-out; }
  .drawer.bottom { left: 0; right: 0; bottom: 0; border-top: 1px solid var(--border, #ddd); box-shadow: 0 -10px 40px rgba(0, 0, 0, 0.25); animation: slide-up 180ms ease-out; }
  .drawer.resizing { -webkit-user-select: none; user-select: none; }
  .hd { display: flex; align-items: center; gap: 10px; padding: 8px 12px; border-bottom: 1px solid var(--border, #ddd); flex: none; min-width: 0; }
  .av { width: 20px; height: 20px; border-radius: 50%; color: #fff; font-size: 9.5px; font-weight: 700; display: inline-grid; place-items: center; flex: none; }
  .s { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .h { color: var(--muted, #777); font-size: 12px; flex: none; }
  .mono { font-family: ui-monospace, monospace; }
  .step { flex: none; display: inline-grid; place-items: center; border: 1px solid var(--border-strong, #ccc); background: var(--card, #fff); color: inherit; border-radius: 5px; padding: 2px 6px; cursor: pointer; }
  .step:disabled { opacity: 0.4; cursor: default; }
  .close { flex: none; border: 0; background: transparent; color: var(--muted, #777); cursor: pointer; padding: 0 4px; }
  .split { flex: 1; min-height: 0; min-width: 0; }
  @keyframes fade { from { opacity: 0; } to { opacity: 1; } }
  @keyframes slide-right { from { transform: translateX(100%); } to { transform: none; } }
  @keyframes slide-up { from { transform: translateY(100%); } to { transform: none; } }
</style>
