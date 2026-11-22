<script lang="ts">
  import type { OpError } from "../generated/OpError";
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { continueRebase } from "../ipc";
  import { errText } from "./conflict";

  let { repoId, info }: { repoId: RepoId; info: OperationInfo | null } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);

  async function go() {
    busy = true;
    error = null;
    try {
      await continueRebase(repoId);
    } catch (e) {
      // Stopping again on the next commit: the banner refreshes, no error.
      if ((e as OpError | null)?.kind !== "conflicts") error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="commit">
  <div class="commit-row">
    <span class="hint">{info && info.conflicted > 0 ? "Resolve the conflicts to continue" : ""}</span>
    <button class="btn primary" disabled={!info || info.conflicted > 0 || busy} onclick={() => void go()}>Continue rebase</button>
  </div>
  {#if error}<pre class="commit-error">{error}</pre>{/if}
</div>

<style>
  .commit { border-top: 1px solid var(--border); padding: 8px 10px; display: flex; flex-direction: column; gap: 6px; }
  .commit-row { display: flex; align-items: center; gap: 8px; }
  .hint { flex: 1; font-size: 11.5px; color: var(--muted); }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.primary { background: var(--blue); border-color: var(--blue); color: #fff; }
  .commit-error { margin: 0; max-height: 120px; overflow: auto; font-family: ui-monospace, monospace; font-size: 11px; white-space: pre-wrap; color: var(--red); }
</style>
