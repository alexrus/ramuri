<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { checkBranchName } from "../ipc";
  import type { NameCheck } from "../generated/NameCheck";
  import type { RepoData } from "../generated/RepoData";
  import type { RepoId } from "../generated/RepoId";
  import { prefixSuggestions } from "./branchName";

  let {
    repoId,
    data = null,
    from = null,
    onSubmit,
    onCancel,
  }: {
    repoId: RepoId;
    data?: RepoData | null;
    from?: string | null;
    onSubmit: (name: string) => void;
    onCancel: () => void;
  } = $props();

  let value = $state("");
  /** Result of the check for `checked`; stale while the user keeps typing. */
  let check = $state<NameCheck | null>(null);
  let checked = $state("");
  let input: HTMLInputElement;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  const prefixes = $derived(data && value !== "" ? prefixSuggestions(data, value) : []);
  const bad = $derived(check !== null && checked === value && check.kind !== "ok" ? check : null);
  const ready = $derived(check?.kind === "ok" && checked === value && value !== "");

  function onInput() {
    clearTimeout(timer);
    // a trailing "/" is a prefix being typed (check-ref-format would reject it)
    if (value === "" || value.endsWith("/")) {
      check = null;
      return;
    }
    const typed = value;
    timer = setTimeout(async () => {
      const mine = ++seq;
      try {
        const r = await checkBranchName(repoId, typed);
        if (mine === seq) {
          check = r;
          checked = typed;
        }
      } catch {
        // validation is advisory: let Enter through, core re-validates on create
        if (mine === seq) {
          check = { kind: "ok" };
          checked = typed;
        }
      }
    }, 150);
  }

  function setValue(v: string) {
    value = v;
    input?.focus();
    onInput();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      if (ready) onSubmit(value);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onCancel();
    }
  }

  onMount(() => input?.focus());
  onDestroy(() => clearTimeout(timer));
</script>

<div class="newb" data-no-drag>
  <input
    bind:this={input}
    class:err={bad !== null}
    type="text"
    spellcheck="false"
    autocomplete="off"
    placeholder={from ? `New branch from ${from}` : "New branch name"}
    aria-label="New branch name"
    bind:value
    oninput={onInput}
    onkeydown={onKey}
  />
  {#if bad}
    <div class="msg">
      {#if bad.kind === "invalid"}Invalid name: {bad.reason}.{:else}A branch with this name already exists.{/if}
      <button class="use" onclick={() => setValue(bad.suggestion)}>Use <b>{bad.suggestion}</b></button>
    </div>
  {:else}
    <div class="hint">
      {#each prefixes as p (p)}
        <button class="pfx" onclick={() => setValue(p)}>{p}</button>
      {/each}
      Enter creates · Esc cancels
    </div>
  {/if}
</div>

<style>
  .newb {
    padding: 2px 4px 4px calc(4px + var(--card-inset, 0px));
    cursor: default;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    font: inherit;
    font-size: 12.5px;
    padding: 4px 8px;
    border-radius: 6px;
    border: 1px solid var(--blue);
    background: var(--window);
    color: var(--text);
    outline: none;
  }
  input.err {
    border-color: var(--red);
  }
  .msg {
    font-size: 11px;
    color: var(--red);
    padding: 4px 2px 0;
  }
  .hint {
    font-size: 11px;
    color: var(--faint);
    padding: 4px 2px 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 8px;
    align-items: center;
  }
  button.use,
  button.pfx {
    font: inherit;
    font-size: 11px;
    background: none;
    border: none;
    padding: 0;
    cursor: pointer;
    color: var(--blue);
  }
  button.use {
    margin-left: 4px;
  }
  button.use b {
    font-weight: 600;
  }
</style>
