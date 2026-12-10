<script lang="ts">
  import type { Snippet } from "svelte";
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

  const sections = [
    { title: "Appearance", d: "How Ramuri looks." },
    { title: "Git views", d: "Changes, History and Tree, diffs." },
    { title: "Sync", d: "Which repos stay active, fetching and pulling, GitHub." },
    { title: "Tools", d: "Programs Ramuri hands work to." },
    { title: "Agents", d: "The agent list in the sidebar and Claude Code setup." },
    { title: "Notifications", d: "macOS notifications." },
    { title: "Docker", d: "Compose projects in the sidebar." },
  ];

  const slug = (t: string) => t.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

  let pageEl = $state<HTMLElement>();
  let current = $state(slug(sections[0].title));

  // Matches a section or sub-group id, or its title: `#github`, `#tools` and `#Git views` all work.
  function scrollToSection(section: string) {
    pageEl?.querySelector(`[id="${slug(decodeURIComponent(section))}"]`)?.scrollIntoView({ block: "start" });
  }

  /** The settings selection itself: each `openSettings` call is a new object, so asking for the
   *  same section again (after scrolling away) scrolls again. */
  let { request }: { request?: { section?: string } } = $props();

  $effect(() => {
    if (request?.section) scrollToSection(request.section);
  });

  // The contents list marks the last section whose top has scrolled past the top of the page.
  function onScroll() {
    if (!pageEl) return;
    const top = pageEl.getBoundingClientRect().top + 40;
    let id = slug(sections[0].title);
    for (const s of sections) {
      const el = document.getElementById(slug(s.title));
      if (el && el.getBoundingClientRect().top <= top) id = el.id;
    }
    current = id;
  }
</script>

{#snippet group(title: string | null, body: Snippet, id?: string)}
  {#if title}<h3 {id}>{title}</h3>{/if}
  <div class="card">{@render body()}</div>
{/snippet}

<div class="settings">
  <main class="page" bind:this={pageEl} onscroll={onScroll}>
    <div class="col">
      <h1>Settings</h1>
      <p class="lead">Changes save as you make them.</p>
      {#each sections as s (s.title)}
        <section id={slug(s.title)}>
          <h2>{s.title}</h2>
          <p class="sd">{s.d}</p>
          {#if s.title === "Appearance"}
            {#snippet appearance()}<General fields={["theme", "size", "sidebar"]} />{/snippet}
            {@render group(null, appearance)}
          {:else if s.title === "Git views"}
            {#snippet layout()}<StagedPosition /><DetailsPosition />{/snippet}
            {#snippet diffs()}<General fields={["wrap"]} />{/snippet}
            {#snippet files()}<FileGroups />{/snippet}
            {@render group("Layout", layout)}
            {@render group("Diffs", diffs)}
            {@render group("File groups", files)}
          {:else if s.title === "Sync"}
            {#snippet repos()}<General fields={["activity"]} /><FetchPull />{/snippet}
            {#snippet github()}<GitHubSection />{/snippet}
            {@render group("Repositories", repos)}
            {@render group("GitHub", github, "github")}
          {:else if s.title === "Tools"}
            {#snippet editor()}<ExternalEditor />{/snippet}
            {#snippet generator()}<GeneratorTool />{/snippet}
            {@render group("Editor", editor)}
            {@render group("Commit messages", generator)}
          {:else if s.title === "Agents"}
            {#snippet list()}<AgentsSettings parts={["list"]} />{/snippet}
            {#snippet claude()}<AgentsSettings parts={["claude"]} />{/snippet}
            {@render group("Agent list", list)}
            {@render group("Claude Code", claude)}
          {:else if s.title === "Notifications"}
            {#snippet notify()}<AgentsSettings parts={["notifications"]} />{/snippet}
            {@render group("Notify me when", notify)}
          {:else if s.title === "Docker"}
            {#snippet docker()}<DockerSettings />{/snippet}
            {@render group(null, docker)}
          {/if}
        </section>
      {/each}
    </div>
  </main>
  <nav class="toc" aria-label="On this page">
    <div class="tt">On this page</div>
    {#each sections as s (s.title)}
      <a
        href={`#${slug(s.title)}`}
        class:on={current === slug(s.title)}
        onclick={(e) => {
          e.preventDefault();
          scrollToSection(s.title);
        }}>{s.title}</a>
    {/each}
  </nav>
</div>

<style>
  .settings { height: 100%; display: grid; grid-template-columns: minmax(0, 1fr) 170px; background: var(--window); container-type: inline-size; }
  .page { min-height: 0; overflow-y: auto; padding: 24px 28px 40vh; }
  .col { max-width: 640px; margin: 0 auto; }
  h1 { margin: 0; font-size: 20px; font-weight: 700; color: var(--text); }
  .lead { margin: 2px 0 6px; font-size: 12px; color: var(--muted); }
  section { scroll-margin-top: 12px; }
  h2 { margin: 28px 0 2px; font-size: 15px; font-weight: 700; color: var(--text); }
  .sd { margin: 0 0 8px; font-size: 12px; color: var(--muted); }
  h3 { margin: 14px 4px 6px; font-size: 11px; font-weight: 700; color: var(--faint); text-transform: uppercase; letter-spacing: 0.05em; scroll-margin-top: 12px; }
  .card { background: var(--card); border: 1px solid var(--border); border-radius: 9px; padding: 0 14px; }
  /* Rows come from several components: one line between any two, none above the first. */
  .card > :global(* + *) { border-top: 1px solid var(--border); }
  .card > :global(:first-child) { border-top: 0; }
  .toc { border-left: 1px solid var(--border); padding: 24px 10px 0; display: flex; flex-direction: column; }
  .tt { font-size: 11px; font-weight: 700; color: var(--faint); text-transform: uppercase; letter-spacing: 0.05em; padding: 0 10px 8px; }
  .toc a { padding: 5px 10px; font-size: 12.5px; color: var(--muted); text-decoration: none; border-left: 2px solid transparent; }
  .toc a:hover { color: var(--text); }
  .toc a.on { color: var(--blue); border-left-color: var(--blue); font-weight: 600; }
  @container (max-width: 640px) {
    .settings { grid-template-columns: minmax(0, 1fr); }
    .toc { display: none; }
  }
  /* On/off settings render as macOS-style switches (still checkboxes for keyboard and screen readers). */
  .settings :global(input[type="checkbox"].switch) {
    appearance: none; margin: 0; width: 30px; height: 18px; border-radius: 9px; position: relative; cursor: pointer;
    background: var(--border-strong); transition: background 0.12s;
  }
  .settings :global(input[type="checkbox"].switch::after) {
    content: ""; position: absolute; top: 2px; left: 2px; width: 14px; height: 14px; border-radius: 50%;
    background: #fff; box-shadow: 0 1px 2px rgba(0, 0, 0, 0.3); transition: left 0.12s;
  }
  .settings :global(input[type="checkbox"].switch:checked) { background: var(--green); }
  .settings :global(input[type="checkbox"].switch:checked::after) { left: 14px; }
  .settings :global(input[type="checkbox"].switch:focus-visible) { outline: 3px solid var(--blue-bg); }
</style>
