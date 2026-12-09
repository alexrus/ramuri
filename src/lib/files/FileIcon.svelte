<script lang="ts">
  import Icon from "../ui/Icon.svelte";
  import { fileIcon, folderIcon } from "./icons";

  let { name, dir = false, open = false }: { name: string; dir?: boolean; open?: boolean } = $props();
</script>

<Icon name={dir ? folderIcon(open) : fileIcon(name)} class="fi" />

<style>
  :global(.i.fi) { width: 16px; height: 16px; color: var(--muted); stroke-width: 1.75; }
</style>
