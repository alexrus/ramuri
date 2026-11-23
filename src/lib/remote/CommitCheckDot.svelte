<script lang="ts">
  import type { ChecksState } from "../generated/ChecksState";

  let { state }: { state: ChecksState | undefined } = $props();
  const cls = $derived(
    state === "passed" ? "ci-pass" : state === "failed" ? "ci-fail" : state === "running" ? "ci-run" : "ci-none",
  );
  const label = $derived(
    state === "passed" ? "Checks passed" : state === "failed" ? "Checks failed" : state === "running" ? "Checks running" : "No checks",
  );
</script>

<span class="dot {cls}" title={label}></span>

<style>
  .dot { width: 9px; height: 9px; border-radius: 50%; justify-self: center; background: var(--faint); }
  .dot.ci-pass { background: var(--green); }
  .dot.ci-fail { background: var(--red); }
  .dot.ci-none { background: var(--faint); }
  .dot.ci-run { background: var(--yellow); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
</style>
