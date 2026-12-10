<script lang="ts">
  import type { CommitInspector } from "../stores/commitInspector.svelte";
  import type { DetailsPosition } from "../generated/DetailsPosition";
  import ResizeHandle from "../layout/ResizeHandle.svelte";
  import ResizableSplit from "../layout/ResizableSplit.svelte";
  import { MIN_DETAILS_WIDTH, type ListWidth } from "../layout/listWidth.svelte";
  import { drawerBottom, drawerPx, drawerRight, MIN_DRAWER_HEIGHT } from "../layout/drawerSize.svelte";
  import CommitDetails from "./CommitDetails.svelte";
  import CommitDiff from "./CommitDiff.svelte";

  // Overlay for the selected commit, absolutely positioned inside a `position: relative` tab body.
  // No backdrop: the commit list underneath stays clickable.
  let {
    inspector,
    position,
    detailsWidth,
    onsize,
  }: {
    inspector: CommitInspector;
    position: DetailsPosition;
    /** Width of the inner details | diff split. */
    detailsWidth: ListWidth;
    /** Reports the shown size in px (0 while closed), e.g. for the list end inset. */
    onsize?: (px: number) => void;
  } = $props();

  const open = $derived(inspector.selectedCommit !== null);
  const right = $derived(position === "right");
  const fraction = $derived(right ? drawerRight : drawerBottom);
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
    <ResizableSplit width={detailsWidth} label="Resize commit details" testid="drawer-detail-body">
      {#snippet list()}
        <CommitDetails {inspector} />
      {/snippet}
      {#snippet detail()}
        <CommitDiff {inspector} />
      {/snippet}
    </ResizableSplit>
  </aside>
{/if}

<style>
  .drawer { position: absolute; z-index: 5; background: var(--bg, #fff); min-width: 0; min-height: 0; }
  .drawer.right { top: 0; right: 0; bottom: 0; border-left: 1px solid var(--border, #ddd); box-shadow: -6px 0 16px rgba(0, 0, 0, 0.12); animation: slide-right 120ms ease-out; }
  .drawer.bottom { left: 0; right: 0; bottom: 0; border-top: 1px solid var(--border, #ddd); box-shadow: 0 -6px 16px rgba(0, 0, 0, 0.12); animation: slide-up 120ms ease-out; }
  .drawer.resizing { -webkit-user-select: none; user-select: none; }
  @keyframes slide-right { from { transform: translateX(100%); } to { transform: none; } }
  @keyframes slide-up { from { transform: translateY(100%); } to { transform: none; } }
</style>
