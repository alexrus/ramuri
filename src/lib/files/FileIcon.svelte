<script lang="ts">
  import { fileIcon, folderIcon } from "./icons";

  let { name, dir = false, open = false }: { name: string; dir?: boolean; open?: boolean } = $props();

  const icon = $derived(dir ? folderIcon(name, open) : fileIcon(name));
</script>

<img class="fi fi-dark" class:swap={icon.light} src={icon.dark} alt="" width="16" height="16" draggable="false" />
{#if icon.light}<img class="fi fi-light" src={icon.light} alt="" width="16" height="16" draggable="false" />{/if}

<style>
  .fi { flex: none; width: 16px; height: 16px; }
  .fi-light { display: none; }
  /* same theme selectors as theme.css: an explicit data-theme wins over the OS */
  :global(:root[data-theme="light"]) .fi-dark.swap { display: none; }
  :global(:root[data-theme="light"]) .fi-light { display: inline; }
  @media (prefers-color-scheme: light) {
    :global(:root:not([data-theme="dark"])) .fi-dark.swap { display: none; }
    :global(:root:not([data-theme="dark"])) .fi-light { display: inline; }
  }
</style>
