<script lang="ts">
  import type { Snippet } from "svelte";
  import { patchSettings, settings } from "../stores/settings.svelte";
  import { clampWidth, DEFAULT_SIDEBAR_WIDTH } from "./width";

  let { sidebar, detail }: { sidebar: Snippet; detail: Snippet } = $props();

  // null while idle: the persisted width is used; a number while dragging.
  let live = $state<number | null>(null);
  let startX = 0;
  let startWidth = 0;

  const persisted = $derived(settings.value?.ui.sidebarWidth ?? DEFAULT_SIDEBAR_WIDTH);
  const width = $derived(live ?? persisted);

  // Bumped by every new gesture; a finished persist only clears `live` if it is still the newest.
  let seq = 0;

  function down(e: PointerEvent) {
    seq++;
    startX = e.clientX;
    startWidth = width;
    live = startWidth;
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (live === null) return;
    live = clampWidth(startWidth + e.clientX - startX);
  }

  function up(e: PointerEvent) {
    if (live === null) return;
    const final = clampWidth(startWidth + e.clientX - startX);
    if (final === startWidth) {
      live = null;
      return;
    }
    live = final;
    void persist(seq, final);
  }

  async function persist(id: number, sidebarWidth: number) {
    try {
      await patchSettings({ ui: { sidebarWidth } });
    } catch (err) {
      console.error("failed to persist sidebar width", err);
    } finally {
      if (id === seq) live = null;
    }
  }

  function reset() {
    live = DEFAULT_SIDEBAR_WIDTH;
    void persist(++seq, DEFAULT_SIDEBAR_WIDTH);
  }
</script>

<div class="window" class:resizing={live !== null}>
  <aside class="sidebar" data-testid="sidebar" style:width="{width}px">
    {@render sidebar()}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="handle"
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={up}
      ondblclick={reset}
    ></div>
  </aside>
  <section class="detail">
    {@render detail()}
  </section>
</div>

<style>
  .window { display: flex; height: 100%; }
  .sidebar {
    position: relative;
    flex: none;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .detail { flex: 1; min-width: 0; min-height: 0; background: var(--window); }
  .handle { position: absolute; top: 0; bottom: 0; right: -4px; width: 8px; cursor: col-resize; z-index: 4; touch-action: none; }
  .handle::after { content: ""; position: absolute; top: 0; bottom: 0; left: 3px; width: 2px; background: transparent; transition: background 0.15s; }
  .handle:hover::after, .resizing .handle::after { background: var(--blue); }
  .resizing { cursor: col-resize; user-select: none; }
</style>
