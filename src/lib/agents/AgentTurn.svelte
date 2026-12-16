<script lang="ts">
  import type { AgentDetail } from "../generated/AgentDetail";
  import type { AgentInfo } from "../generated/AgentInfo";
  import { clock } from "../ui/clock.svelte";
  import { clockTime, isWaiting } from "./logic";
  import Markdown from "./Markdown.svelte";
  import SubagentCards from "./SubagentCards.svelte";
  import ToolLine from "./ToolLine.svelte";
  import TurnLanes from "./TurnLanes.svelte";
  import TurnSteps from "./TurnSteps.svelte";
  import { groupSteps, relPath, subagentLanes, turnRange } from "./turn";

  /** `onopen` is null when there is no target to open; "Open agent to answer" is then hidden. */
  let {
    agent,
    detail,
    hooksOn,
    onopen,
  }: { agent: AgentInfo; detail: AgentDetail | null; hooksOn: boolean; onopen: (() => void) | null } = $props();

  const done = $derived(agent.state === "done");
  const activity = $derived(detail?.activity ?? []);
  const steps = $derived(groupSteps(activity, done));
  const current = $derived(!done && steps.length > 0 ? steps.length - 1 : null);
  let hovered = $state<number | null>(null);
  const highlighted = $derived(hovered ?? current);
  const range = $derived(detail ? turnRange(detail, agent, clock.now) : null);
  const laneSubs = $derived(detail && range ? subagentLanes(detail.subagents, range) : []);
  const cardSubs = $derived(range ? laneSubs.map((l) => l.sub) : (detail?.subagents ?? []));
  const showLanes = $derived(!!detail && !!range && (activity.length > 0 || laneSubs.length > 0));
  const tone = $derived(done ? "done" : isWaiting(agent) ? "wait" : "working");

  const timeOf = (iso: string | null) => (iso && Date.parse(iso) > 9e11 ? clockTime(iso) : "");
  /** The prompt the session started with, then the current turn's when it is a later one. */
  const prompts = $derived.by(() => {
    if (!detail) return [];
    const { firstPrompt, firstPromptAt, prompt, promptAt } = detail;
    const out: { label: string; text: string; time: string }[] = [];
    if (firstPrompt) out.push({ label: "Prompt", text: firstPrompt, time: timeOf(firstPromptAt) });
    if (prompt && (!firstPrompt || promptAt !== firstPromptAt)) {
      out.push({ label: "Latest message", text: prompt, time: timeOf(promptAt) });
    }
    return out;
  });
  const lastText = $derived(activity.filter((e) => e.kind === "text").at(-1));
  /** Tools can run in parallel, so any of them may still be pending. */
  const running = $derived(activity.filter((e) => e.kind === "tool" && e.pending));
  const files = $derived(detail?.filesChanged ?? []);
  const added = $derived(files.reduce((n, f) => n + f.added, 0));
  const removed = $derived(files.reduce((n, f) => n + f.removed, 0));

  const hasNow = $derived(
    !!agent.wait || (done ? !!detail?.lastMessage : !!lastText || running.length > 0),
  );
  const hasTop = $derived(prompts.length > 0 || hasNow);
  const hasBottom = $derived(steps.length > 0 || files.length > 0);
</script>

<div class="turn">
  {#if hasTop}
    <div class="tops" class:two={prompts.length > 0 && hasNow}>
      {#if prompts.length > 0}
        <div class="pr">
          <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="8" r="4" /><path d="M4 21a8 8 0 0 1 16 0" /></svg>
          <div>
            {#each prompts as p, i (p.label)}
              <div class="lb" class:later={i > 0}>{p.label}{#if p.time}<span> · {p.time}</span>{/if}</div>
              <p class="prompt" class:later={i > 0}>{p.text}</p>
            {/each}
          </div>
        </div>
      {/if}
      {#if hasNow}
        <div class="now">
          {#if agent.wait}
            <div class="box {agent.wait.kind}">
              {#if agent.wait.kind === "permission"}
                <div class="bh">{agent.wait.tool === "Bash" ? "Wants to run a command" : `Wants to use ${agent.wait.tool}`}</div>
                <div class="tool">{agent.wait.tool}</div>
                <pre>{agent.wait.input}</pre>
              {:else}
                <div class="bh">{agent.wait.question}</div>
                <div class="opts">
                  {#each agent.wait.options as o (o)}<span class="opt">{o}</span>{/each}
                </div>
              {/if}
              {#if onopen}
                <div class="ask"><button class="btn" onclick={onopen}>Open agent to answer</button></div>
              {/if}
            </div>
          {:else if done}
            {#if detail?.lastMessage}<Markdown text={detail.lastMessage} />{/if}
          {:else}
            <div class="lbl">Right now</div>
            {#if lastText}<p class="h">{lastText.text}</p>{/if}
            {#each running as event, i (i)}
              <div class="rt">
                <ToolLine {event} cwd={agent.cwd} note={hooksOn ? undefined : "running, or waiting for permission"} />
              </div>
            {/each}
          {/if}
        </div>
      {/if}
    </div>
  {/if}

  {#if showLanes && detail && range}
    <TurnLanes
      {steps}
      {activity}
      subagents={detail.subagents}
      {range}
      dropped={detail.activityDropped}
      {tone}
      {highlighted}
      cwd={agent.cwd}
    />
  {/if}

  {#if cardSubs.length > 0}
    <SubagentCards subagents={cardSubs} />
  {/if}

  {#if hasBottom}
    <div class="bot" class:two={steps.length > 0 && files.length > 0}>
      {#if steps.length > 0}
        <section>
          <h4>Steps</h4>
          <TurnSteps {steps} {current} cwd={agent.cwd} onhighlight={(i) => (hovered = i)} />
        </section>
      {/if}
      {#if files.length > 0}
        <section>
          <h4>Files changed <span><span class="add">+{added}</span> <span class="del">−{removed}</span></span></h4>
          <ul class="files">
            {#each files as f (f.path)}
              <li>
                <span class="mono path" title={f.path}>{relPath(f.path, agent.cwd)}</span>
                <span class="add mono">+{f.added}</span>
                <span class="del mono">−{f.removed}</span>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  {/if}
</div>

<style>
  .turn { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
  .tops, .bot { display: grid; grid-template-columns: minmax(0, 1fr); gap: 24px; align-items: start; }
  .tops.two { grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr); }
  .bot.two { grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr); gap: 28px; }
  @container (max-width: 760px) {
    .tops.two, .bot.two { grid-template-columns: minmax(0, 1fr); }
  }
  .pr { display: flex; gap: 10px; align-items: flex-start; min-width: 0; }
  .pr > .i { margin-top: 3px; color: var(--muted); }
  .lb, .lbl { font-size: 12px; color: var(--muted); font-weight: 600; }
  .lb span { font-weight: 400; color: var(--faint); }
  .lbl { color: var(--blue); }
  .prompt { margin: 0; font-size: 14px; line-height: 1.5; max-width: 80ch; white-space: pre-wrap; overflow-wrap: anywhere; }
  .lb.later { margin-top: 12px; }
  .prompt.later { font-size: 13px; color: var(--muted); }
  .now { min-width: 0; }
  .h { margin: 2px 0 0; font-size: 16px; font-weight: 600; line-height: 1.4; overflow-wrap: anywhere; }
  .rt { margin-top: 7px; }
  .box { border-radius: 10px; padding: 14px 16px; background: var(--orange-bg); }
  .bh { font-weight: 600; font-size: 15px; }
  .tool { font-size: 12px; color: var(--muted); margin-top: 4px; }
  pre { margin: 9px 0 0; padding: 9px 11px; border-radius: 7px; background: var(--window); font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; white-space: pre-wrap; word-break: break-word; }
  .opts { display: flex; flex-direction: column; gap: 6px; margin-top: 10px; }
  .opt { padding: 7px 11px; border-radius: 7px; background: var(--window); font-size: 13px; }
  .ask { margin-top: 12px; }
  .btn { font: inherit; font-size: 12px; padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover { background: var(--card-hover); }
  h4 { margin: 0 0 8px; font-size: 12px; font-weight: 600; color: var(--muted); }
  h4 > span { font-weight: 400; color: var(--faint); }
  .files { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .files li { display: flex; gap: 10px; align-items: center; padding: 5px 0; min-width: 0; font-size: 12px; }
  .mono { font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; }
  .path { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .add { color: var(--green); }
  .del { color: var(--red); }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
</style>
