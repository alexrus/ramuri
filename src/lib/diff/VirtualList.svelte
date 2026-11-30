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
  } = $props();

  let scroller: HTMLElement | undefined = $state();
  let scrollTop = $state(0);
  let viewport = $state(0);

  function measure() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    viewport = scroller.clientHeight;
  }

  onMount(() => {
    measure();
    if (typeof ResizeObserver === "undefined" || !scroller) return;
    const ro = new ResizeObserver(measure);
    ro.observe(scroller);
    return () => ro.disconnect();
  });

  const start = $derived(Math.max(0, Math.floor(scrollTop / rowHeight) - overscan));
  const end = $derived(
    Math.min(count, Math.floor(scrollTop / rowHeight) + Math.ceil(viewport / rowHeight) + overscan),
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
      const h = el.clientHeight;
      el.scrollTop = Math.max(0, i * rowHeight - (h - rowHeight) / 2);
      measure();
    });
  });
</script>

<div class="scroller" bind:this={scroller} onscroll={measure}>
  <div class="spacer" style:height="{count * rowHeight}px">
    {#each indices as i (i)}
      <div class="slot" style:top="{i * rowHeight}px" style:height="{rowHeight}px">
        {@render row(i)}
      </div>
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
  .slot {
    position: absolute;
    left: 0;
    min-width: 100%;
  }
</style>
