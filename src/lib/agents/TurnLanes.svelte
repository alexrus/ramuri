<script lang="ts">
  import type { AgentEvent } from "../generated/AgentEvent";
  import type { SubagentInfo } from "../generated/SubagentInfo";
  import { clock } from "../ui/clock.svelte";
  import { clockTime, subagentLine } from "./logic";
  import { axisLabels, percent, subagentLanes, toolKind, toolLabel, type Range, type Step } from "./turn";

  let {
    steps,
    activity,
    subagents,
    range,
    dropped,
    tone,
    highlighted,
    cwd,
  }: {
    steps: Step[];
    activity: AgentEvent[];
    subagents: SubagentInfo[];
    range: Range;
    dropped: boolean;
    tone: "working" | "wait" | "done";
    highlighted: number | null;
    cwd: string;
  } = $props();

  const uid = $props.id();

  const round = (n: number) => Math.round(n * 100) / 100;
  /** A label is about this wide; the narrower the track, the more percent it needs. */
  const LABEL_PX = 90;
  let trackWidth = $state(0);
  let axisTrack = $state<HTMLElement>();
  $effect(() => {
    const el = axisTrack;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => (trackWidth = el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  });
  const labels = $derived(axisLabels(steps, range, trackWidth > 0 ? Math.max(9, (LABEL_PX / trackWidth) * 100) : 9));
  const lanes = $derived(subagentLanes(subagents, range));
  const ticks = $derived(
    activity
      .filter((e) => e.kind === "tool")
      .map((e) => {
        const k = toolKind(e);
        return { left: percent(e.at, range), cls: k === "search" ? "read" : k === "create" ? "edit" : k, title: `${clockTime(e.at)} ${toolLabel(e, cwd)}` };
      }),
  );
  const band = $derived.by(() => {
    if (highlighted === null || !steps[highlighted]) return null;
    const from = percent(steps[highlighted].at, range);
    const to = steps[highlighted + 1] ? percent(steps[highlighted + 1].at, range) : 100;
    return { left: round(from), width: round(Math.max(to - from, 0)) };
  });
  const present = $derived(new Set(ticks.map((t) => t.cls)));
  const LEGEND = [
    ["read", "read or search"],
    ["edit", "edit"],
    ["run", "command"],
    ["other", "other"],
  ] as const;
  const MAIN_COLOR = { working: "--blue", wait: "--orange", done: "--green" } as const;
  const SUB_COLOR: Record<SubagentInfo["state"], string> = {
    running: "--blue",
    needsPermission: "--orange",
    done: "--green",
    failed: "--red",
    stopped: "--faint",
  };
  const title = (s: SubagentInfo) => s.description ?? `Subagent ${s.agentId.slice(0, 7)}`;
  /** Live and failed subagents show their state in the cards below; the others on hover and focus. */
  const quiet = (s: SubagentInfo) => s.state === "done" || s.state === "stopped";
</script>

<div class="lanes">
  <div class="lane ax">
    <span></span>
    <div class="trk num" bind:this={axisTrack}>
      {#each labels as l (l.n)}
        <span class:end={l.end} style:left="{round(l.left)}%">{l.n} · {l.at}</span>
      {/each}
    </div>
  </div>
  <div class="lane">
    <div class="nm"><b>Main agent</b></div>
    <div class="trk">
      <span class="rb" style:left="0" style:right="0" style="--c: var({MAIN_COLOR[tone]})"></span>
      {#if band}<span class="band" style:left="{band.left}%" style:width="{band.width}%"></span>{/if}
      {#each ticks as t, i (i)}
        <span class="tk {t.cls}" title={t.title} style:left="calc({round(t.left)}% + 2px)"></span>
      {/each}
    </div>
  </div>
  {#each lanes as l (l.sub.agentId)}
    <div class="lane">
      <div class="nm mut">
        {#if quiet(l.sub)}
          <!-- Focusable so keyboard users get the same tooltip as hover. -->
          <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
          <span class="sn" tabindex="0" aria-describedby="{uid}-{l.sub.agentId}">{title(l.sub)}</span>
          <span class="tip" id="{uid}-{l.sub.agentId}" role="tooltip">{subagentLine(l.sub, clock.now)}</span>
        {:else}
          <span title={title(l.sub)}>{title(l.sub)}</span>
        {/if}
      </div>
      <div class="trk">
        <span
          class="rb"
          style:left="{round(l.from)}%"
          style:width="{round(Math.max(l.to - l.from, 0))}%"
          style="--c: var({SUB_COLOR[l.sub.state]})"
        ></span>
        {#each l.ticks as t, i (i)}
          <span class="tk read" style:left="calc({round(t)}% + 2px)"></span>
        {/each}
      </div>
    </div>
  {/each}
  {#if dropped}<p class="drop">Earlier activity is not shown</p>{/if}
  {#if present.size > 0}
    <div class="lg">
      {#each LEGEND as [k, label] (k)}
        {#if present.has(k)}<span><i class="sw {k}"></i>{label}</span>{/if}
      {/each}
    </div>
  {/if}
</div>

<style>
  .lanes { padding: 10px 16px 12px; position: relative; background: var(--card); border: 1px solid var(--border); border-radius: 9px; }
  .lane { display: grid; grid-template-columns: 200px minmax(0, 1fr); gap: 14px; align-items: center; height: 32px; }
  .nm { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; position: relative; }
  .mut { color: var(--muted); }
  .sn:focus-visible { outline: 2px solid var(--blue); outline-offset: 2px; border-radius: 3px; }
  .tip { display: none; position: absolute; left: 0; top: 100%; z-index: 3; padding: 4px 8px; border-radius: 6px; background: var(--card); border: 1px solid var(--border-strong); box-shadow: 0 6px 18px rgba(0, 0, 0, 0.18); font-size: 12px; color: var(--text); white-space: nowrap; }
  .nm:hover .tip, .nm:focus-within .tip { display: block; }
  .trk { position: relative; height: 100%; }
  .rb { position: absolute; top: 7px; height: 18px; min-width: 4px; border-radius: 5px; background: color-mix(in srgb, var(--c) 20%, transparent); }
  .tk { position: absolute; top: 10px; width: 4px; height: 12px; border-radius: 2px; background: var(--c, var(--faint)); }
  .tk.read { --c: var(--faint); }
  .tk.edit { --c: var(--green); }
  .tk.run { --c: var(--violet); }
  .tk.other { --c: var(--teal); }
  .band { position: absolute; top: 0; bottom: 0; background: color-mix(in srgb, var(--blue) 13%, transparent); border-radius: 4px; transition: left 0.15s, width 0.15s; }
  .ax { height: 22px; font-size: 11px; color: var(--faint); }
  .ax .trk span { position: absolute; top: 3px; white-space: nowrap; }
  .ax .trk span.end { transform: translateX(-100%); }
  .num { font-variant-numeric: tabular-nums; }
  .drop { margin: 6px 0 0; font-size: 11.5px; color: var(--orange); }
  .lg { display: flex; gap: 14px; font-size: 11.5px; color: var(--muted); margin-top: 6px; flex-wrap: wrap; }
  .sw { display: inline-block; width: 4px; height: 11px; border-radius: 2px; margin-right: 6px; vertical-align: -1px; }
  .sw.read { background: var(--faint); }
  .sw.edit { background: var(--green); }
  .sw.run { background: var(--violet); }
  .sw.other { background: var(--teal); }
  @container (max-width: 760px) { .lane { grid-template-columns: 100px minmax(0, 1fr); } }
  @media (prefers-reduced-motion: reduce) { .band { transition: none; } }
</style>
