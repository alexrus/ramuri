<script lang="ts">
  import type { Snippet } from "svelte";
  import ResizeHandle from "./ResizeHandle.svelte";
  import { clampListWidth, MIN_DETAILS_WIDTH, type ListWidth } from "./listWidth.svelte";

  // Two-column grid: `list` | `detail`, with a drag handle on the boundary.
  // Snippets render as direct grid items; the handle sits in an out-of-flow slot.
  let {
    width,
    label,
    open = true,
    detailMin = MIN_DETAILS_WIDTH,
    testid,
    list,
    detail,
  }: {
    width: ListWidth;
    label: string;
    /** false: `list` takes the whole row, no handle, `detail` not rendered. */
    open?: boolean;
    /** Room `detail` always keeps; the list shrinks first. */
    detailMin?: number;
    testid?: string;
    list: Snippet;
    detail?: Snippet;
  } = $props();

  let el = $state<HTMLElement | null>(null);
  let containerWidth = $state(0);
  // Set only while dragging.
  let live = $state<number | null>(null);
  let resizing = $state(false);

  // Observe the element itself: it also resizes on sidebar drags, not only on window resizes.
  $effect(() => {
    if (!el) return;
    const node = el;
    const measure = () => (containerWidth = node.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    return () => ro.disconnect();
  });

  // Display-time clamp only: a smaller container never overwrites the stored width.
  const shown = $derived(clampListWidth(live ?? width.value, containerWidth, width.min, detailMin));
  const clampLive = (px: number) => clampListWidth(px, el?.clientWidth ?? 0, width.min, detailMin);

  function end(px: number, changed: boolean) {
    // A click without movement must not store the (possibly container-clamped) display width.
    if (changed) width.value = px;
    live = null;
  }
</script>

<div
  class="split"
  class:resizing
  bind:this={el}
  style:grid-template-columns={open ? `${shown}px 1fr` : "1fr"}
  data-testid={testid}
>
  {@render list()}
  {#if open}
    {@render detail?.()}
    <div class="slot" style:left="{shown}px">
      <ResizeHandle
        {label}
        width={shown}
        clamp={clampLive}
        bind:resizing
        onmove={(px) => (live = px)}
        onend={end}
        onreset={() => (width.value = width.default)}
      />
    </div>
  {/if}
</div>

<style>
  .split { position: relative; display: grid; height: 100%; min-height: 0; min-width: 0; }
  .split.resizing { cursor: col-resize; -webkit-user-select: none; user-select: none; }
  /* Zero-width marker on the column boundary; ResizeHandle centers itself on its right edge. */
  .slot { position: absolute; top: 0; bottom: 0; width: 0; }
</style>
