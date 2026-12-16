<script lang="ts">
  import type { AgentEvent } from "../generated/AgentEvent";
  import { toolKind, toolLabel } from "./turn";

  let { event, cwd, note }: { event: AgentEvent; cwd: string; note?: string } = $props();

  const kind = $derived(toolKind(event));
</script>

<span class="tool" class:now={event.pending}>
  <svg class="i" class:spin={event.pending} viewBox="0 0 24 24" aria-hidden="true">
    {#if event.pending}
      <path d="M21 12a9 9 0 1 1-6.22-8.56" />
    {:else if kind === "read"}
      <path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z" /><circle cx="12" cy="12" r="3" />
    {:else if kind === "search"}
      <circle cx="11" cy="11" r="7" /><path d="m21 21-4.3-4.3" />
    {:else if kind === "edit"}
      <path d="M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5z" />
    {:else if kind === "create"}
      <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" /><path d="M12 11v6" /><path d="M9 14h6" />
    {:else if kind === "run"}
      <path d="m4 17 6-5-6-5" /><path d="M12 19h8" />
    {:else}
      <circle cx="12" cy="12" r="3" />
    {/if}
  </svg>
  <span class="t mono" title={event.target ?? event.text}>{toolLabel(event, cwd)}</span>
  {#if note}<span class="note">{note}</span>{/if}
</span>

<style>
  .tool { display: flex; gap: 8px; align-items: center; min-width: 0; color: var(--muted); font-size: 12px; }
  .tool.now { color: var(--blue); }
  .tool.now .t { color: var(--text); }
  .t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .mono { font-family: "SF Mono", ui-monospace, Menlo, monospace; font-size: 11.5px; }
  .note { flex: none; color: var(--faint); font-size: 11px; }
  .i { width: 14px; height: 14px; flex: none; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; }
  .spin { animation: ag-spin 1.2s linear infinite; }
  @keyframes ag-spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
