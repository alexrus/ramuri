<script lang="ts">
  import type { Pill } from "./logic";

  let {
    kind,
    name,
    sync = null,
    emphasized = false,
  }: {
    kind: Pill["kind"] | "pr";
    name: string;
    sync?: string | null;
    emphasized?: boolean;
  } = $props();
</script>

<span class="ref {kind}" class:em={emphasized} title={sync ? `${name} ${sync}` : name}>
  {#if kind === "tag"}
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M3 12V4h8l10 10-8 8z" /><circle cx="7.5" cy="7.5" r="1" /></svg>
  {:else if kind !== "pr"}
    <svg viewBox="0 0 24 24" aria-hidden="true"
      ><circle cx="6" cy="6" r="2" /><circle cx="6" cy="18" r="2" /><circle cx="18" cy="8" r="2" /><path
        d="M6 8v8M18 10c0 4-6 3-12 6"
      /></svg
    >
  {/if}
  <span class="n">{name}</span>
  {#if sync}<span class="sync">{sync}</span>{/if}
</span>

<style>
  .ref { display: inline-flex; align-items: center; gap: 3px; flex: none; max-width: 220px; font-size: 11px; font-weight: 600; padding: 0 6px; height: 18px; border-radius: 9px; border: 1px solid var(--border); background: var(--card); color: var(--text); white-space: nowrap; }
  .n { overflow: hidden; text-overflow: ellipsis; }
  .ref.head { color: var(--blue); border-color: var(--blue); }
  .ref.head.em { background: var(--blue); border-color: var(--blue); color: #fff; }
  .ref.em { font-weight: 700; border-color: var(--blue); }
  .ref.remote { color: var(--muted); font-weight: 500; border-style: dashed; }
  .ref.tag { color: var(--yellow); border-color: color-mix(in srgb, var(--yellow) 45%, transparent); }
  .ref.pr { color: var(--green); border-color: color-mix(in srgb, var(--green) 45%, transparent); }
  .sync { font-weight: 400; opacity: 0.8; }
  svg { width: 10px; height: 10px; flex: none; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }
</style>
