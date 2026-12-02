<script lang="ts">
  import type { TerminalInfo } from "../generated/TerminalInfo";
  import { terminalRowView } from "../terminals/rowView";

  let {
    terminal,
    selected = false,
    onSelect,
    onClose,
  }: {
    terminal: TerminalInfo;
    selected?: boolean;
    onSelect: () => void;
    /** Per-terminal close; the button is hidden without it. */
    onClose?: () => void;
  } = $props();

  const view = $derived(terminalRowView(terminal));
</script>

<div
  class="row term"
  class:selected
  class:running={view.tone === "running"}
  role="button"
  tabindex="0"
  title={view.title}
  onclick={onSelect}
  onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onSelect()}
>
  <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="m4 17 6-6-6-6" /><path d="M12 19h8" /></svg>
  <span class="lbl" class:exited={view.tone === "exited"}>{view.text}</span>
  {#if onClose}
  <button
    class="t-close"
    data-no-drag
    aria-label="Close terminal"
    title="Close terminal"
    onclick={(e) => {
      e.stopPropagation();
      onClose();
    }}
  >
    <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d="M18 6 6 18" /><path d="m6 6 12 12" /></svg>
  </button>
  {/if}
</div>

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 8px 4px calc(8px + var(--card-inset, 0px));
    border-radius: 6px;
    min-height: 28px;
    box-sizing: border-box;
    cursor: pointer;
    color: var(--muted);
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px;
  }
  .row:hover {
    background: var(--card-hover);
  }
  .row.selected {
    background: var(--selected);
  }
  .lbl {
    color: var(--text);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.running .lbl {
    color: var(--green);
    font-weight: 600;
  }
  .lbl.exited {
    color: var(--red);
    font-weight: 400;
  }
  .t-close {
    all: unset;
    margin-left: auto;
    color: var(--faint);
    padding: 2px;
    cursor: pointer;
    display: inline-flex;
  }
  .row:hover .t-close {
    color: var(--text);
  }
  .i {
    width: 14px;
    height: 14px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
