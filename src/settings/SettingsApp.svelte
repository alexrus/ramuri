<script lang="ts">
  import General from "./General.svelte";
  import StagedPosition from "./StagedPosition.svelte";
  import DetailsPosition from "./DetailsPosition.svelte";
  import FileGroups from "./FileGroups.svelte";
  import GeneratorTool from "./GeneratorTool.svelte";
  import FetchPull from "./FetchPull.svelte";
  import ExternalEditor from "./ExternalEditor.svelte";
  import GitHubSection from "./GitHubSection.svelte";
  import DockerSettings from "./DockerSettings.svelte";
  import AgentsSettings from "./AgentsSettings.svelte";
  import { onMount } from "svelte";
  import { on } from "../lib/ipc";

  // Section titles only; Spec 2 and later fill each section.
  const sections = ["General", "File groups", "Fetch & pull", "GitHub", "Tools", "Docker", "Agents"];

  const slug = (t: string) => t.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

  // Matches a section id or title, so `#tools` and `#Fetch & pull` both work.
  function scrollToSection(section: string) {
    const wanted = slug(decodeURIComponent(section));
    const title = sections.find((t) => slug(t) === wanted);
    if (title) document.getElementById(slug(title))?.scrollIntoView({ block: "start" });
  }

  // A just-shown window can miss the event, so the hash covers the first open.
  onMount(() => {
    if (location.hash.length > 1) scrollToSection(location.hash.slice(1));
    let unlisten: (() => void) | undefined;
    let disposed = false;
    on("settings-focus-section", (p) => scrollToSection(p.section))
      .then((u) => (disposed ? u() : (unlisten = u)))
      .catch(() => {});
    return () => {
      disposed = true;
      unlisten?.();
    };
  });
</script>

<main class="settings">
  {#each sections as title (title)}
    <section id={slug(title)}>
      <h2>{title}</h2>
      {#if title === "General"}
        <General />
        <StagedPosition />
        <DetailsPosition />
      {:else if title === "File groups"}
        <FileGroups />
      {:else if title === "Fetch & pull"}
        <FetchPull />
      {:else if title === "GitHub"}
        <GitHubSection />
      {:else if title === "Tools"}
        <ExternalEditor />
        <GeneratorTool />
      {:else if title === "Docker"}
        <DockerSettings />
      {:else if title === "Agents"}
        <AgentsSettings />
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
