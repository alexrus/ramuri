<script lang="ts">
  // Drag handle on an edge of its parent (parent must be `position: relative`).
  // axis "x" (default): vertical bar on the right edge; with `reverse`, on the left edge.
  // axis "y": horizontal bar on the top edge. `reverse` flips the drag direction, so a panel
  // anchored on the opposite side grows when the pointer moves toward the start of the axis.
  // `width` is the current size along the axis. The parent owns the size, the clamp and any persistence.
  let {
    width,
    axis = "x",
    reverse = false,
    clamp,
    label,
    resizing = $bindable(false),
    onstart,
    onmove,
    onend,
    onreset,
  }: {
    width: number;
    axis?: "x" | "y";
    reverse?: boolean;
    clamp: (px: number) => number;
    label: string;
    resizing?: boolean;
    onstart?: () => void;
    onmove: (px: number) => void;
    onend: (px: number, changed: boolean) => void;
    onreset: () => void;
  } = $props();

  let startPos = 0;
  let startWidth = 0;

  const pos = (e: PointerEvent) => (axis === "y" ? e.clientY : e.clientX);
  const sized = (e: PointerEvent) => clamp(startWidth + (reverse ? -1 : 1) * (pos(e) - startPos));

  // Page-wide: the pointer can leave the parent while dragging and would select text there.
  // `body.resizing` also covers `.selectable` areas, which opt back into selection (theme.css).
  function blockSelection(on: boolean) {
    const st = document.body.style as CSSStyleDeclaration & { webkitUserSelect: string };
    st.userSelect = on ? "none" : "";
    st.webkitUserSelect = on ? "none" : "";
    document.body.classList.toggle("resizing", on);
  }

  // Unmounted mid-drag (e.g. its panel closed): `up` never runs, so release the page-wide block here.
  $effect(() => () => {
    if (resizing) blockSelection(false);
  });

  function down(e: PointerEvent) {
    // Keeps the browser from starting a text selection gesture from the handle.
    e.preventDefault();
    startPos = pos(e);
    startWidth = width;
    resizing = true;
    blockSelection(true);
    onstart?.();
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
    onmove(startWidth);
  }

  function move(e: PointerEvent) {
    if (!resizing) return;
    onmove(sized(e));
  }

  function up(e: PointerEvent) {
    if (!resizing) return;
    resizing = false;
    blockSelection(false);
    const final = sized(e);
    onend(final, final !== startWidth);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="handle"
  class:y={axis === "y"}
  class:reverse
  class:active={resizing}
  role="separator"
  aria-orientation={axis === "y" ? "horizontal" : "vertical"}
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
  .handle.reverse { right: auto; left: -4px; }
  .handle.y { top: -4px; bottom: auto; left: 0; right: 0; width: auto; height: 8px; cursor: row-resize; }
  .handle.y::after { top: 3px; bottom: auto; left: 0; right: 0; width: auto; height: 2px; }
  .handle:hover::after, .handle.active::after { background: var(--blue); }
</style>
