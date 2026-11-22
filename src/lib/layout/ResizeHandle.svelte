<script lang="ts">
  // Vertical drag handle on the right edge of its parent (parent must be `position: relative`).
  // The parent owns the width, the clamp and any persistence.
  let {
    width,
    clamp,
    label,
    resizing = $bindable(false),
    onstart,
    onmove,
    onend,
    onreset,
  }: {
    width: number;
    clamp: (px: number) => number;
    label: string;
    resizing?: boolean;
    onstart?: () => void;
    onmove: (px: number) => void;
    onend: (px: number, changed: boolean) => void;
    onreset: () => void;
  } = $props();

  let startX = 0;
  let startWidth = 0;

  // Page-wide: the pointer can leave the parent while dragging and would start a text selection there.
  function blockSelection(on: boolean) {
    const st = document.body.style as CSSStyleDeclaration & { webkitUserSelect: string };
    st.userSelect = on ? "none" : "";
    st.webkitUserSelect = on ? "none" : "";
  }

  function down(e: PointerEvent) {
    startX = e.clientX;
    startWidth = width;
    resizing = true;
    blockSelection(true);
    onstart?.();
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    onmove(startWidth);
  }

  function move(e: PointerEvent) {
    if (!resizing) return;
    onmove(clamp(startWidth + e.clientX - startX));
  }

  function up(e: PointerEvent) {
    if (!resizing) return;
    resizing = false;
    blockSelection(false);
    const final = clamp(startWidth + e.clientX - startX);
    onend(final, final !== startWidth);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="handle"
  class:active={resizing}
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={onreset}
></div>

<style>
  .handle { position: absolute; top: 0; bottom: 0; right: -4px; width: 8px; cursor: col-resize; z-index: 4; touch-action: none; }
  .handle::after { content: ""; position: absolute; top: 0; bottom: 0; left: 3px; width: 2px; background: transparent; transition: background 0.15s; }
  .handle:hover::after, .handle.active::after { background: var(--blue); }
</style>
