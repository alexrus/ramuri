<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { openInEditor } from "../ipc";
  import { openSettings } from "../stores/selection.svelte";
  import { errText } from "./conflict";

  let { repoId, path }: { repoId: RepoId; path: string } = $props();

  let error = $state<string | null>(null);

  async function open(e: MouseEvent) {
    e.stopPropagation();
    error = null;
    try {
      await openInEditor(repoId, path);
    } catch (err) {
      const m = errText(err);
      if (m.includes("No external editor set")) void openSettings("tools");
      else error = m;
    }
  }
</script>

<button class="btn" title="Open {path} in your editor" onclick={open}>Open in editor</button>
{#if error}<span class="err">{error}</span>{/if}

<style>
  .btn { font: inherit; font-size: 11px; padding: 1px 7px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
  .err { color: var(--red); font-size: 11px; margin-left: 4px; }
</style>
