<script lang="ts">
  import { onMount } from "svelte";
  import type { RepoId } from "../generated/RepoId";
  import { closeFiles, openFiles } from "../stores/files.svelte";

  let { repoId, source }: { repoId: RepoId; source: RepoId } = $props();

  onMount(() => {
    openFiles(repoId, source);
    return closeFiles;
  });
</script>

<div class="files-panel"></div>
