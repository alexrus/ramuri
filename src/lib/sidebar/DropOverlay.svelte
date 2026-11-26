<script lang="ts">
  let { count }: { count: number } = $props();
</script>

<div class="drop-ov" role="status">
  <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
    ><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="m7 10 5 5 5-5" /><path d="M12 15V3" /></svg
  >
  Drop to add {count} {count === 1 ? "folder" : "folders"}
</div>

<style>
  /* A banner at the top, so the cards (and the insertion marker) stay visible while aiming. */
  .drop-ov {
    position: absolute;
    top: 8px;
    left: 8px;
    right: 8px;
    padding: 8px 10px;
    border: 2px dashed var(--blue);
    border-radius: 10px;
    background: color-mix(in srgb, var(--sidebar) 85%, var(--blue));
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--blue);
    font-weight: 600;
    font-size: 13px;
    z-index: 3;
    pointer-events: none;
  }
  .i {
    width: 16px;
    height: 16px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
