<script lang="ts">
  import { pickAndAddRepos } from "./ipc";
</script>

<section class="empty-main">
  <span class="big">
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"
      ><circle cx="6" cy="6" r="2.5" /><circle cx="6" cy="18" r="2.5" /><circle cx="18" cy="8" r="2.5" /><path d="M6 8.5v7" /><path d="M18 10.5c0 4-12 2-12 5" /></svg
    >
  </span>
  <b>Add your first repository</b>
  <span>Drop one or more Git folders from Finder onto the sidebar,<br />or pick a folder.</span>
  <button class="btn primary" onclick={() => void pickAndAddRepos()}>Add repository…</button>
</section>

<style>
  .empty-main {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    color: var(--muted);
    text-align: center;
    font-size: 13px;
  }
  .big {
    width: 64px;
    height: 64px;
    border-radius: 16px;
    background: var(--badge);
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .i {
    width: 30px;
    height: 30px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  b {
    color: var(--text);
    font-size: 16px;
  }
  .btn {
    font: inherit;
    font-size: 12px;
    padding: 5px 14px;
    border-radius: 6px;
    border: 1px solid var(--blue);
    background: var(--blue);
    color: var(--card);
    cursor: pointer;
  }
</style>
