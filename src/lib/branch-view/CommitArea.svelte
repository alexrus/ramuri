<script lang="ts">
  import type { RepoData } from "../generated/RepoData";
  import { settings } from "../stores/settings.svelte";
  import {
    branchView,
    cancelGenerate,
    doCommit,
    generate,
    setAmend,
    setDraft,
  } from "../stores/branchView.svelte";
  import { amendPushed, cliLabel, commitState, viewSettings } from "./changes";
  import GenerateStatus from "./GenerateStatus.svelte";
  import Icon from "../ui/Icon.svelte";

  let { data, stagedCount }: { data: RepoData | null; stagedCount: number } = $props();

  const generator = $derived(viewSettings(settings.value).generator);
  const cli = $derived(generator === "none" ? null : generator);
  const unborn = $derived(data?.head.kind === "unborn");
  const pushed = $derived(data ? amendPushed(data) : false);
  // Amend stays as the user left it, but only counts while the snapshot still allows it.
  const amend = $derived(branchView.amend && !unborn && !pushed);
  const generation = $derived(branchView.generation);
  const cs = $derived(
    commitState({
      stagedCount,
      message: branchView.draft,
      amend,
      unborn,
      pushed,
      operation: data?.operation ?? { kind: "none" },
      generator,
      generatorFound: !!cli && !!branchView.generators?.[cli],
      generating: !!generation,
    }),
  );
</script>

<div class="commit">
  <div class="msg-wrap">
    <textarea
      aria-label="Commit message"
      placeholder="Commit message"
      value={branchView.draft}
      readonly={!!generation}
      oninput={(e) => setDraft(e.currentTarget.value)}
    ></textarea>
    {#if cs.generateVisible && cli && !generation}
      <button
        class="btn gen"
        title="Generate with {cliLabel(cli)} from staged changes"
        disabled={cs.generateDisabled}
        onclick={() => void generate()}><Icon name="spark" />Generate</button
      >
    {/if}
    {#if cli && (generation || branchView.genError)}
      <GenerateStatus
        cli={generation?.cli ?? branchView.genError?.cli ?? cli}
        running={!!generation}
        {stagedCount}
        startedAt={generation?.startedAt ?? 0}
        error={branchView.genError}
        onCancel={cancelGenerate}
        retryDisabled={cs.generateDisabled}
        onRetry={() => void generate()}
      />
    {/if}
  </div>
  {#if cs.guard}
    <div class="guard">{cs.guard}</div>
  {/if}
  <div class="commit-row">
    <label title={cs.amendTooltip ?? undefined}>
      <input
        type="checkbox"
        checked={amend}
        disabled={cs.amendDisabled}
        onchange={(e) => void setAmend(e.currentTarget.checked)}
      />
      Amend last commit
    </label>
    <button
      class="btn primary"
      data-testid="commit-btn"
      disabled={cs.commitDisabled || branchView.committing}
      onclick={() => void doCommit()}><Icon name="check" />{cs.commitLabel}</button
    >
  </div>
  {#if branchView.commitError}
    <pre class="commit-error selectable" data-testid="commit-error">{branchView.commitError}</pre>
  {/if}
</div>

<style>
  .commit { border-top: 1px solid var(--border, #ddd); padding: 8px 10px; display: flex; flex-direction: column; gap: 6px; }
  .msg-wrap { position: relative; border: 1px solid var(--border, #ddd); border-radius: 6px; overflow: hidden; background: var(--card, transparent); }
  textarea {
    display: block;
    width: 100%;
    box-sizing: border-box;
    min-height: 64px;
    resize: vertical;
    border: 0;
    outline: none;
    padding: 6px 8px;
    font: inherit;
    font-size: 12px;
    background: transparent;
    color: inherit;
  }
  textarea[readonly] { opacity: 0.6; }
  .gen { position: absolute; right: 6px; top: 6px; }
  .guard { font-size: 11.5px; color: var(--amber, #b7791f); }
  .commit-row { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-size: 12px; }
  label { display: flex; align-items: center; gap: 4px; }
  .btn {
    font: inherit;
    font-size: 12px;
    padding: 3px 10px;
    border-radius: 6px;
    border: 1px solid var(--border-strong, #ccc);
    background: var(--card, transparent);
    color: var(--text, inherit);
    cursor: pointer;
  }
  .btn { display: inline-flex; align-items: center; gap: 5px; }
  .btn:disabled { opacity: 0.5; cursor: default; }
  .commit-error {
    margin: 0;
    max-height: 120px;
    overflow: auto;
    font-family: ui-monospace, monospace;
    font-size: 11px;
    white-space: pre-wrap;
    color: var(--red, #c0392b);
  }
</style>
