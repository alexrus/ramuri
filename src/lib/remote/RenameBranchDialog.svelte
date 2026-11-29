<script lang="ts">
  import { onMount } from "svelte";
  import { checkBranchName, renameBranch } from "../ipc";
  import type { NameCheck } from "../generated/NameCheck";
  import type { OpError } from "../generated/OpError";
  import type { RepoId } from "../generated/RepoId";

  let {
    repoId,
    branch,
    upstream,
    prNumber,
    onClose,
    onRenamed,
  }: {
    repoId: RepoId;
    branch: string;
    /** Short tracking ref (`origin/x`), null when none exists. */
    upstream: string | null;
    /** Number of the branch's open PR, if any. */
    prNumber: number | null;
    onClose: () => void;
    onRenamed: (newName: string) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let value = $state(branch);
  /** Result of the check for `checked`; stale while the user keeps typing. */
  let check = $state<NameCheck | null>(null);
  let checked = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let input: HTMLInputElement;
  let seq = 0;

  const name = $derived(value.trim());
  const bad = $derived(check !== null && checked === name && check.kind !== "ok" ? check : null);
  const ready = $derived(!busy && name !== "" && name !== branch && check?.kind === "ok" && checked === name);

  async function onInput() {
    const typed = name;
    const mine = ++seq;
    if (typed === "" || typed === branch) {
      check = null;
      return;
    }
    let r: NameCheck;
    try {
      r = await checkBranchName(repoId, typed);
    } catch {
      // Advisory only: git validates again on rename.
      r = { kind: "ok" };
    }
    if (mine === seq) {
      check = r;
      checked = typed;
    }
  }

  function useSuggestion(s: string) {
    value = s;
    input?.focus();
    void onInput();
  }

  async function confirm() {
    if (!ready) return;
    busy = true;
    error = null;
    const newName = name;
    try {
      await renameBranch(repoId, branch, newName);
      onRenamed(newName);
      onClose();
    } catch (e) {
      error = (e as OpError)?.message ?? String(e);
    } finally {
      busy = false;
    }
  }

  // Enter submits only from the name field; on a button it keeps its default.
  function onInputKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      void confirm();
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && !busy) {
      e.preventDefault();
      onClose();
    }
  }

  onMount(() => {
    input?.focus();
    input?.select();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" data-no-drag onkeydown={onKey}>
  <div class="dialog selectable" role="dialog" aria-modal="true" aria-label={`Rename branch ${branch}`}>
    <h3>Rename branch {branch}</h3>
    <input
      bind:this={input}
      class="name"
      class:bad={bad !== null}
      type="text"
      spellcheck="false"
      autocomplete="off"
      aria-label="New name"
      disabled={busy}
      bind:value
      oninput={onInput}
      onkeydown={onInputKey}
    />
    {#if bad}
      <p class="err">
        {#if bad.kind === "invalid"}Invalid name: {bad.reason}.{:else}A branch with this name already exists.{/if}
        <button class="use" onclick={() => useSuggestion(bad.suggestion)}>Use <b>{bad.suggestion}</b></button>
      </p>
    {/if}
    {#if upstream}
      <p class="sub">{upstream} is not renamed. The branch keeps tracking {upstream}.</p>
    {/if}
    {#if prNumber !== null}
      <p class="sub">PR #{prNumber} stays on {branch}.</p>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="actions">
      <button class="btn" onclick={onClose} disabled={busy}>Cancel</button>
      <button class="btn primary" onclick={confirm} disabled={!ready}>Rename</button>
    </div>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: flex; align-items: center; justify-content: center; z-index: 100; cursor: default; }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; width: 440px; max-width: calc(100vw - 32px); display: flex; flex-direction: column; gap: 10px; }
  h3 { margin: 0; font-size: 14px; word-break: break-all; }
  .name { font: inherit; font-size: 12.5px; padding: 5px 8px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .name.bad { border-color: var(--red); }
  .sub { margin: 0; font-size: 12px; color: var(--muted); }
  .err { margin: 0; font-size: 12px; color: var(--red); }
  .use { font: inherit; font-size: 12px; border: none; background: none; color: var(--text); cursor: pointer; padding: 0 0 0 6px; text-decoration: underline; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .btn { font: inherit; font-size: 12px; padding: 4px 12px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.5; cursor: default; }
</style>
