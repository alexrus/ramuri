<script lang="ts">
  import type { AgentInfo } from "../generated/AgentInfo";
  import { rowMeta } from "../agents/logic";

  let {
    agent,
    worktreeName,
    selected = false,
    showCacheTimer,
    now,
    onSelect,
  }: {
    agent: AgentInfo;
    worktreeName: string | null;
    selected?: boolean;
    showCacheTimer: boolean;
    now: Date;
    onSelect: () => void;
  } = $props();

  const meta = $derived(rowMeta(agent, worktreeName, now));
  const waiting = $derived(agent.state === "needsPermission" || agent.state === "asksQuestion");
  const cold = $derived(meta.cache === "cold");
  const toolName = $derived(agent.tool === "codex" ? "Codex" : "Claude Code");
</script>

<!-- No buttons on purpose: a row only selects. -->
<div
  class="row ag {waiting ? 'wait' : agent.state === 'working' ? 'work' : 'done'}"
  class:selected
  role="treeitem"
  aria-selected={selected}
  tabindex="0"
  title={agent.title}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <svg class="i ico" viewBox="0 0 24 24" aria-hidden="true">
    {#if agent.state === "working"}
      <path d="M21 12a9 9 0 1 1-6.22-8.56" />
    {:else if agent.state === "needsPermission"}
      <path d="M18 11V6a2 2 0 0 0-4 0v1" /><path d="M14 10V4a2 2 0 0 0-4 0v2" /><path d="M10 10.5V6a2 2 0 0 0-4 0v8" /><path d="M18 8a2 2 0 1 1 4 0v6a8 8 0 0 1-8 8h-2c-2.8 0-4.5-.86-5.99-2.34l-3.6-3.6a2 2 0 0 1 2.83-2.82L7 15" />
    {:else if agent.state === "asksQuestion"}
      <circle cx="12" cy="12" r="9" /><path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3" /><path d="M12 17h.01" />
    {:else}
      <circle cx="12" cy="12" r="9" /><path d="m8.5 12 2.5 2.5 4.5-5" />
    {/if}
  </svg>
  <span class="lbl">{agent.title}</span>
  <span class="tool" role="img" aria-label={toolName} title={toolName}>{agent.tool === "codex" ? "Cx" : "CC"}</span>
  <span class="meta">
    {#if meta.kind === "why" && agent.state === "asksQuestion"}
      <!-- "⚠" always shows; the text hides as the row narrows (container queries below). -->
      <span class="why" title="needs your attention"
        ><svg class="i tri" data-icon="attention" viewBox="0 0 24 24" aria-hidden="true"
          ><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z" /><path d="M12 9v4" /><path d="M12 17h.01" /></svg
        ><span class="full">waiting</span><span class="short">waiting</span></span
      >
    {:else if meta.kind === "why"}
      <span class="why">{meta.text}</span>
    {:else if meta.kind === "where"}
      <span class="where"
        ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 3v18" /><path d="M3 8h8" /><path d="M3 16h8" /><rect x="11" y="5" width="10" height="6" rx="1.5" /><rect x="11" y="13" width="10" height="6" rx="1.5" /></svg>{meta.text}</span
      >
    {:else if meta.kind === "hint"}
      <span class="hint">{meta.text}</span>
    {:else if meta.kind === "background"}
      <span class="chipn background"
        ><svg class="i spin" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.22-8.56" /></svg>{meta.text}</span
      >
    {:else if meta.kind === "cache" && showCacheTimer}
      <span class="cache" class:cold={meta.text === "cold"}
        ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.07-2.14-.22-4.05 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.15.43-2.29 1-3a2.5 2.5 0 0 0 2.5 2.5z" /></svg>{meta.text}</span
      >
    {/if}
    {#if meta.cache !== null && showCacheTimer}
      <span class="cache" class:cold
        ><svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.07-2.14-.22-4.05 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.15.43-2.29 1-3a2.5 2.5 0 0 0 2.5 2.5z" /></svg>{meta.cache}</span
      >
    {/if}
  </span>
</div>

<style>
  .tool { flex: none; font-size: 9px; font-weight: 600; line-height: 1; padding: 2px 4px; border-radius: 4px; background: var(--badge); color: var(--muted); }
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px calc(8px + var(--card-inset, 0px));
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    font-size: 12.5px;
    /* the attention label picks its form from the row width */
    container-type: inline-size;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.wait {
    background: var(--orange-bg);
  }
  .row.selected {
    background: var(--selected);
  }
  .lbl {
    flex: 1;
    min-width: 0;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ico {
    width: 15px;
    height: 15px;
  }
  .work .ico {
    color: var(--blue);
    animation: ag-spin 1.4s linear infinite;
  }
  .wait .ico,
  .wait .lbl {
    color: var(--orange);
    font-weight: 650;
  }
  .done .ico {
    color: var(--green);
  }
  .done .lbl {
    color: var(--muted);
  }
  .meta {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex: none;
    font-size: 11px;
    color: var(--muted);
  }
  .why {
    color: var(--orange);
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .tri {
    width: 13px;
    height: 13px;
    color: var(--orange);
  }
  .short {
    display: none;
  }
  @container (max-width: 380px) {
    .full {
      display: none;
    }
    .short {
      display: inline;
    }
  }
  @container (max-width: 300px) {
    .short {
      display: none;
    }
  }
  .chipn {
    font-size: 11px;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--blue-bg);
    color: var(--blue);
    font-weight: 600;
    display: inline-flex;
    gap: 4px;
    align-items: center;
  }
  .chipn .i {
    width: 10px;
    height: 10px;
  }
  .spin {
    animation: ag-spin 1.2s linear infinite;
  }
  .hint {
    color: color-mix(in srgb, var(--orange) 70%, var(--muted));
  }
  .where,
  .cache {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    font-weight: 400;
  }
  .where .i,
  .cache .i {
    width: 11px;
    height: 11px;
  }
  .cache {
    color: var(--orange);
  }
  .cache.cold {
    color: var(--faint);
  }
  @keyframes ag-spin {
    to {
      transform: rotate(360deg);
    }
  }
  .i {
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
