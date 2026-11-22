<script lang="ts">
  import type { OperationInfo } from "../generated/OperationInfo";
  import type { RepoId } from "../generated/RepoId";
  import { commit } from "../ipc";
  import { commitMergeState, errText } from "./conflict";

  let { repoId, info }: { repoId: RepoId; info: OperationInfo | null } = $props();

  let text = $state("");
  let edited = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  // Prefill from MERGE_MSG until the user types.
  $effect(() => {
    const m = info?.mergeMessage ?? "";
    if (!edited) text = m;
  });
  const st = $derived(commitMergeState(info?.conflicted ?? 0));

  async function doCommit() {
    busy = true;
    error = null;
    try {
      const r = await commit(repoId, text, false);
      if (r.exitCode !== 0 || r.cancelled || r.timedOut) {
        error = r.stderr.trim() || r.stdout.trim() || (r.timedOut ? "git commit timed out" : "git commit failed");
      }
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="commit">
  <div class="msg-wrap">
    <textarea
      aria-label="Commit message"
      value={text}
      oninput={(e) => {
        edited = true;
        text = e.currentTarget.value;
      }}
    ></textarea>
  </div>
  <div class="commit-row">
    <button class="btn primary" disabled={!info || st.disabled || busy || text.trim() === ""} onclick={() => void doCommit()}>{st.label}</button>
  </div>
  {#if error}<pre class="commit-error">{error}</pre>{/if}
</div>

<style>
  .commit { border-top: 1px solid var(--border); padding: 8px 10px; display: flex; flex-direction: column; gap: 6px; }
  .msg-wrap { border: 1px solid var(--border); border-radius: 6px; overflow: hidden; background: var(--card); }
  textarea { display: block; width: 100%; min-height: 64px; resize: vertical; border: 0; outline: none; padding: 6px 8px; font: inherit; font-size: 12px; background: transparent; color: inherit; }
  .commit-row { display: flex; justify-content: flex-end; }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .btn.primary { background: var(--blue); border-color: var(--blue); color: #fff; }
  .commit-error { margin: 0; max-height: 120px; overflow: auto; font-family: ui-monospace, monospace; font-size: 11px; white-space: pre-wrap; color: var(--red); }
</style>
