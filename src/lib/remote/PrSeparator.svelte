<script lang="ts">
  import type { BranchPr } from "../generated/BranchPr";
  import { openGithubUrl } from "../ipc";

  let { pr }: { pr: BranchPr } = $props();
  // Errors are ignored on purpose: no noise.
  const open = () => void openGithubUrl(pr.url).catch(() => {});
</script>

<div class="sep">
  <button class="link" onclick={open}>#{pr.number} {pr.isDraft ? "draft" : "open"} ↗</button>
</div>

<style>
  .sep { display: flex; align-items: center; gap: 10px; color: var(--muted); font-size: 11px; text-transform: uppercase; letter-spacing: 0.08em; padding: 10px 8px; }
  .sep::before, .sep::after { content: ""; flex: 1; height: 1px; background: var(--border); }
  .link { font: inherit; letter-spacing: inherit; text-transform: inherit; color: inherit; background: none; border: none; padding: 0; cursor: pointer; }
  .link:hover { color: var(--text); text-decoration: underline; }
</style>
