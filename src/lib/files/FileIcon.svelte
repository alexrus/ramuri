<script lang="ts">
  import { fileIcon, folderIcon } from "./icons";

  let { name, dir = false, open = false }: { name: string; dir?: boolean; open?: boolean } = $props();

  const icon = $derived(dir ? folderIcon(name, open) : fileIcon(name));
</script>

<img class="fi fi-dark" class:swap={icon.light} src={icon.dark} alt="" width="16" height="16" draggable="false" />
{#if icon.light}<img class="fi fi-light" src={icon.light} alt="" width="16" height="16" draggable="false" />{/if}

<style>
  .fi { flex: none; width: 16px; height: 16px; }
  /* light by default like theme.css (no-preference included); dark only on its dark selectors */
  .fi-dark.swap { display: none; }
  :global(:root[data-theme="dark"]) .fi-dark.swap { display: inline; }
  :global(:root[data-theme="dark"]) .fi-light { display: none; }
  @media (prefers-color-scheme: dark) {
    :global(:root:not([data-theme="light"])) .fi-dark.swap { display: inline; }
    :global(:root:not([data-theme="light"])) .fi-light { display: none; }
  }
</style>
