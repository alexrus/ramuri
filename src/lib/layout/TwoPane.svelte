<script lang="ts">
  import type { Snippet } from "svelte";
  import { patchSettings, settings } from "../stores/settings.svelte";
  import { MIN_DETAILS_WIDTH } from "./listWidth.svelte";
  import ResizeHandle from "./ResizeHandle.svelte";
  import { clampWidth, DEFAULT_SIDEBAR_WIDTH } from "./width";

  let { sidebar, detail }: { sidebar: Snippet; detail: Snippet } = $props();

  // null while idle: the persisted width is used; a number while dragging.
  let live = $state<number | null>(null);
  let resizing = $state(false);

  const persisted = $derived(settings.value?.ui.sidebarWidth ?? DEFAULT_SIDEBAR_WIDTH);
  const width = $derived(live ?? persisted);

  // Bumped by every new gesture; a finished persist only clears `live` if it is still the newest.
  let seq = 0;

  function end(final: number, changed: boolean) {
    if (!changed) {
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

<div class="window" class:resizing>
  <!-- max-width: a zoomed window can be narrower in CSS px than sidebar + details. -->
  <aside class="sidebar" data-testid="sidebar" style:width="{width}px" style:max-width="calc(100% - {MIN_DETAILS_WIDTH}px)">
    {@render sidebar()}
    <ResizeHandle
      label="Resize sidebar"
      {width}
      clamp={clampWidth}
      bind:resizing
      onstart={() => seq++}
      onmove={(px) => (live = px)}
      onend={end}
      onreset={reset}
    />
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
  .resizing { cursor: col-resize; -webkit-user-select: none; user-select: none; }
</style>
