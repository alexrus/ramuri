<script lang="ts">
  // static drop zone
</script>

<div class="dropzone">
  <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
    ><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="m7 10 5 5 5-5" /><path d="M12 15V3" /></svg
  >
  Drop Git folders here
</div>

<style>
  .dropzone {
    border: 1.5px dashed var(--border-strong);
    border-radius: 9px;
    padding: 22px 14px;
    text-align: center;
    color: var(--muted);
    font-size: 12px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }
  .i {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
