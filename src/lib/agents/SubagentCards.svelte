<script lang="ts">
  import type { SubagentInfo } from "../generated/SubagentInfo";
  import { clock } from "./clock.svelte";
  import { secondsAge, sparkBuckets, subagentHeader, subagentLine } from "./logic";

  let { subagents }: { subagents: SubagentInfo[] } = $props();

  const FINISHED_SHOWN = 10;

  let showAll = $state(false);
  /** Own 1 s clock, only while something runs; the shared clock ticks every 30 s. */
  let now = $state(clock.now);

  const isRunning = (s: SubagentInfo) => s.state === "running" || s.state === "needsPermission";
  const running = $derived(subagents.filter(isRunning));
  const finished = $derived(subagents.filter((s) => !isRunning(s)));
  const shownFinished = $derived(showAll ? finished : finished.slice(0, FINISHED_SHOWN));
  const anyRunning = $derived(running.length > 0);
  $effect(() => {
    if (!anyRunning) return;
    const id = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(id);
  });
  const title = (s: SubagentInfo) => s.description ?? `Subagent ${s.agentId.slice(0, 7)}`;
  const bars = (s: SubagentInfo) => {
    const b = sparkBuckets(s.stepTimes, now);
    const max = Math.max(1, ...b);
    return b.map((n) => (n === 0 ? 2 : 3 + Math.round((n / max) * 11)));
  };
</script>

{#snippet head(s: SubagentInfo)}
  <div class="sa-h">
    <span class="d">{title(s)}</span>
    {#if s.agentType}<span class="tag">{s.agentType}</span>{/if}
    {#if s.model}<span class="tag">{s.model}</span>{/if}
    {#if s.background === true}<span class="tag bg">background</span>{/if}
  </div>
{/snippet}

{#if subagents.length > 0}
  <section>
    <h4>{subagentHeader(subagents)}</h4>
    <div class="sagrid">
      {#each running as s (s.agentId)}
        <div class="sa {s.state === 'needsPermission' ? 'wait' : 'running'}">
          {@render head(s)}
          <div class="sa-m">
            <span>{subagentLine(s, now)}</span>
            <span class="spark" aria-hidden="true">
              {#each bars(s) as h, i (i)}<i style="height: {h}px"></i>{/each}
            </span>
          </div>
          {#if s.current}
            <div class="sa-now">
              <svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>
              <span class="txt mono">{s.current.text}</span>
              <span class="faint">{secondsAge(s.current.at, now)}</span>
            </div>
          {/if}
          {#if s.recent.length > 0}
            <ul class="sa-trail">
              {#each s.recent as ev, i (i)}<li class="txt mono">{ev.text}</li>{/each}
            </ul>
          {/if}
        </div>
      {/each}
      {#each shownFinished as s (s.agentId)}
        <div class="sa {s.state === 'failed' ? 'failed' : s.state === 'stopped' ? 'stopped' : 'finished'}">
          {@render head(s)}
          <div class="sa-m"><span>{subagentLine(s, now)}</span></div>
        </div>
      {/each}
      {#if !showAll && finished.length > FINISHED_SHOWN}
        <button class="more" onclick={() => (showAll = true)}>Show all ({finished.length})</button>
      {/if}
    </div>
  </section>
{/if}

<style>
  h4 { margin: 0 0 6px; font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); }
  .sagrid { display: flex; flex-direction: column; gap: 8px; }
  .sa { border: 1px solid var(--border); border-radius: 8px; background: var(--card); padding: 9px 12px; min-width: 0; }
  .sa.running { border-left: 3px solid var(--blue); }
  .sa.wait { border-left: 3px solid var(--orange); }
  .sa.finished { border-left: 3px solid var(--green); opacity: 0.85; }
  .sa.failed { border-left: 3px solid var(--red); }
  .sa.stopped { border-left: 3px solid var(--faint); opacity: 0.85; }
  .sa-h { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .d { font-weight: 600; flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tag { font-size: 10.5px; padding: 0 6px; border-radius: 4px; border: 1px solid var(--border); color: var(--muted); background: var(--badge); }
  .tag.bg { color: var(--violet); border-color: color-mix(in srgb, var(--violet) 40%, transparent); background: transparent; }
  .sa-m { display: flex; gap: 12px; align-items: center; color: var(--muted); font-size: 12px; margin-top: 3px; }
  .sa-now { display: flex; gap: 8px; align-items: center; margin-top: 6px; font-size: 12.5px; padding: 5px 8px; border-radius: 6px; background: var(--badge); }
  .txt { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mono { font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; }
  .faint { color: var(--faint); font-size: 11px; flex: none; }
  .spark { display: flex; gap: 2px; align-items: flex-end; height: 14px; }
  .spark i { width: 3px; background: color-mix(in srgb, var(--blue) 55%, transparent); border-radius: 1px; display: block; }
  .sa-trail { list-style: none; margin: 6px 0 0; padding: 0 0 0 4px; font-size: 12px; color: var(--muted); display: flex; flex-direction: column; gap: 2px; }
  .sa-trail li { flex: none; }
  .more { align-self: flex-start; font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .more:hover { background: var(--card-hover); }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; color: var(--blue); }
  .spin { animation: ag-spin 1.2s linear infinite; }
  @keyframes ag-spin { to { transform: rotate(360deg); } }
</style>
