<script lang="ts">
  import { clockTime } from "./logic";
  import ToolLine from "./ToolLine.svelte";
  import { stepSummary, type Step } from "./turn";

  let {
    steps,
    current,
    cwd,
    onhighlight,
  }: { steps: Step[]; current: number | null; cwd: string; onhighlight: (i: number | null) => void } = $props();
</script>

<ol class="steps">
  {#each steps as s, i (i)}
    <!-- Hover and focus only highlight the lane; the summary is the keyboard control. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <li
      class="s"
      onmouseenter={() => onhighlight(i)}
      onmouseleave={() => onhighlight(null)}
      onfocusin={() => onhighlight(i)}
      onfocusout={() => onhighlight(null)}
    >
      <span class="no" class:cur={i === current}>{i + 1}</span>
      {#if s.tools.length > 0}
        <details open={i === current}>
          <summary>
            <p class="title">{s.title}</p>
            <p class="mini">{stepSummary(s.tools)}</p>
          </summary>
          <ul class="tools">
            {#each s.tools as t, j (j)}
              <li><ToolLine event={t} {cwd} /></li>
            {/each}
          </ul>
        </details>
      {:else}
        <div><p class="title">{s.title}</p></div>
      {/if}
      <span class="fnt num">{clockTime(s.at)}</span>
    </li>
  {/each}
</ol>

<style>
  .steps { list-style: none; margin: 0; padding: 0; }
  .s { display: grid; grid-template-columns: 22px minmax(0, 1fr) auto; gap: 10px; padding: 8px; margin: 0 -8px; border-radius: 8px; }
  .s:hover { background: var(--card); }
  .no { width: 22px; height: 22px; border-radius: 50%; display: grid; place-items: center; background: var(--badge); color: var(--muted); font-size: 11.5px; font-weight: 600; flex: none; }
  .no.cur { background: var(--blue-bg); color: var(--blue); }
  details > summary { cursor: pointer; list-style: none; }
  details > summary::-webkit-details-marker { display: none; }
  summary:focus-visible { outline: 2px solid var(--blue); outline-offset: 2px; }
  p { margin: 0; }
  .title { overflow-wrap: anywhere; }
  .mini { font-size: 12px; color: var(--faint); margin-top: 1px; }
  .tools { list-style: none; margin: 6px 0 0; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .fnt { color: var(--faint); font-size: 12px; }
  .num { font-variant-numeric: tabular-nums; }
</style>
