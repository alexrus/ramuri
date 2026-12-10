<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount, untrack } from "svelte";

  let {
    count,
    rowHeight,
    overscan = 20,
    row,
    onEnd,
    onRange,
    scrollToIndex = null,
    measured = false,
    endInset = 0,
  }: {
    count: number;
    rowHeight: number;
    overscan?: number;
    row: Snippet<[number]>;
    onEnd?: () => void;
    /** Called with the rendered window `[start, end)` whenever it changes. */
    onRange?: (start: number, end: number) => void;
    /** When it changes to a number, scrolls that row into view (centered when possible); null never scrolls. */
    scrollToIndex?: number | null;
    /** Rows have their own heights (e.g. wrapped text): each rendered row is measured, unmeasured rows count as `rowHeight`. */
    measured?: boolean;
    /** Px covered at the bottom (e.g. by a drawer): extra scroll space after the last row, and `scrollToIndex` centers above it. */
    endInset?: number;
  } = $props();

  let scroller: HTMLElement | undefined = $state();
  let scrollTop = $state(0);
  let viewport = $state(0);
  let width = 0;

  // Measured mode: known row heights and the mounted slot elements, by row index.
  const heights = new Map<number, number>();
  const slots = new Map<number, HTMLElement>();
  let heightsVersion = $state(0);
  // Top visible row and how far into it the view starts; kept so height changes don't move the content.
  let anchorRow = 0;
  let anchorDelta = 0;

  /** `adjust`: a row above the anchor that changes height shifts the scroll by the same amount. */
  function record(i: number, el: HTMLElement, adjust = true) {
    const h = el.getBoundingClientRect().height;
    const old = heights.get(i) ?? rowHeight;
    // 0 means not laid out (hidden): keep the estimate.
    if (h > 0 && heights.get(i) !== h) {
      heights.set(i, h);
      heightsVersion++;
      if (adjust && measured && scroller && i < anchorRow) {
        scroller.scrollTop += h - old;
        scrollTop = scroller.scrollTop;
      }
    }
  }

  /** Drop every known height, remeasure what is mounted, and bring the anchor row back to the top. */
  function invalidate() {
    heights.clear();
    heightsVersion++;
    slots.forEach((el, i) => record(i, el, false));
    if (!scroller) return;
    const row = Math.min(anchorRow, count);
    scroller.scrollTop = Math.max(0, top(row) + anchorDelta);
    measure();
  }

  function measure() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    viewport = scroller.clientHeight;
    anchorRow = offsets ? rowAt(offsets, scrollTop) : Math.floor(scrollTop / rowHeight);
    anchorDelta = scrollTop - top(anchorRow);
    const w = scroller.clientWidth;
    if (w !== width) {
      width = w;
      // Wrap points moved: every known height is stale.
      if (measured && heights.size > 0) invalidate();
    }
  }

  function measureSlot(el: HTMLElement, i: number) {
    let index = i;
    slots.set(index, el);
    record(index, el);
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => record(index, el));
    ro?.observe(el);
    return {
      update(next: number) {
        slots.delete(index);
        index = next;
        slots.set(index, el);
        record(index, el);
      },
      destroy() {
        ro?.disconnect();
        if (slots.get(index) === el) slots.delete(index);
      },
    };
  }

  // A different row count means different rows, and a mode switch means different layout:
  // drop stale heights and keep the same row at the top.
  let knownCount = untrack(() => count);
  let knownMeasured = untrack(() => measured);
  $effect(() => {
    const c = count;
    const m = measured;
    untrack(() => {
      if (c === knownCount && m === knownMeasured) return;
      const modeChanged = m !== knownMeasured;
      knownCount = c;
      knownMeasured = m;
      if (m || modeChanged) invalidate();
    });
  });

  // offsets[i] = top of row i; offsets[count] = total height. Null in fixed mode.
  const offsets = $derived.by(() => {
    if (!measured) return null;
    void heightsVersion;
    const o = new Array<number>(count + 1);
    o[0] = 0;
    for (let i = 0; i < count; i++) o[i + 1] = o[i] + (heights.get(i) ?? rowHeight);
    return o;
  });

  /** Smallest i in [0, count] with offsets[i] > y, minus one: the row containing y. */
  function rowAt(o: number[], y: number): number {
    let lo = 0;
    let hi = count;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (o[mid + 1] <= y) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  const top = (i: number) => (offsets ? offsets[i] : i * rowHeight);

  onMount(() => {
    measure();
    if (typeof ResizeObserver === "undefined" || !scroller) return;
    const ro = new ResizeObserver(measure);
    ro.observe(scroller);
    return () => ro.disconnect();
  });

  const start = $derived(
    Math.max(0, (offsets ? rowAt(offsets, scrollTop) : Math.floor(scrollTop / rowHeight)) - overscan),
  );
  const end = $derived(
    Math.min(
      count,
      offsets
        ? rowAt(offsets, scrollTop + viewport - 1) + 1 + overscan
        : Math.floor(scrollTop / rowHeight) + Math.ceil(viewport / rowHeight) + overscan,
    ),
  );
  const indices = $derived(Array.from({ length: Math.max(0, end - start) }, (_, i) => start + i));

  $effect(() => {
    const s = start;
    const e = end;
    untrack(() => onRange?.(s, e));
  });

  $effect(() => {
    if (count > 0 && end >= count) onEnd?.();
  });

  $effect(() => {
    const i = scrollToIndex;
    if (i === null || !scroller) return;
    untrack(() => {
      const el = scroller!;
      const h = Math.max(0, el.clientHeight - endInset);
      const rh = (offsets && heights.get(i)) || rowHeight;
      el.scrollTop = Math.max(0, top(i) - (h - rh) / 2);
      measure();
    });
  });
</script>

<div class="scroller" bind:this={scroller} onscroll={measure}>
  <div class="spacer" class:measured style:height="{(offsets ? offsets[count] : count * rowHeight) + endInset}px">
    {#each indices as i (i)}
      {#if measured}
        <div class="slot" style:top="{top(i)}px" use:measureSlot={i}>
          {@render row(i)}
        </div>
      {:else}
        <div class="slot" style:top="{i * rowHeight}px" style:height="{rowHeight}px">
          {@render row(i)}
        </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .scroller {
    overflow: auto;
    height: 100%;
    min-height: 0;
  }
  .spacer {
    position: relative;
    min-width: 100%;
    width: max-content;
  }
  .spacer.measured {
    width: 100%;
  }
  /* Absolute slots shrink to their content; span the row so text can wrap. */
  .spacer.measured .slot {
    right: 0;
  }
  .slot {
    position: absolute;
    left: 0;
    min-width: 100%;
  }
</style>
