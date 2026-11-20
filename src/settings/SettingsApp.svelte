<script lang="ts">
  import General from "./General.svelte";
  import StagedPosition from "./StagedPosition.svelte";
  import FileGroups from "./FileGroups.svelte";
  import GeneratorTool from "./GeneratorTool.svelte";

  // Section titles only; Spec 2 and later fill each section.
  const sections = ["General", "File groups", "Fetch & pull", "GitHub", "Tools"];
</script>

<main class="settings">
  {#each sections as title (title)}
    <section>
      <h2>{title}</h2>
      {#if title === "General"}
        <General />
        <StagedPosition />
      {:else if title === "File groups"}
        <FileGroups />
      {:else if title === "Tools"}
        <GeneratorTool />
      {/if}
    </section>
  {/each}
</main>

<style>
  .settings { height: 100%; overflow-y: auto; padding: 20px 24px; background: var(--window); }
  section { padding: 14px 0; border-bottom: 1px solid var(--border); }
  section:last-child { border-bottom: none; }
  h2 { margin: 0; font-size: 13px; font-weight: 600; color: var(--text); }
</style>
