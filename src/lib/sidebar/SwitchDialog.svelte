<script lang="ts">
  import type { SwitchRequest } from "./switchFlow";

  let {
    req,
    onConfirm,
    onCancel,
  }: {
    req: SwitchRequest;
    onConfirm: (mode: "stash" | "bringAlong") => void;
    onCancel: () => void;
  } = $props();

  let mode = $state<"stash" | "bringAlong">("stash");
  let confirmBtn = $state<HTMLButtonElement>();
  $effect(() => confirmBtn?.focus());

  // Options only make sense for a dirty tree; any other failure is a plain error.
  const showOptions = $derived(req.files.length > 0 || !req.error);
  const verb = $derived(req.kind === "create" ? "Create" : req.kind === "checkout" ? "Checkout" : "Switch");
  const title = $derived(
    req.kind === "create"
      ? `Create ${req.target}`
      : req.kind === "checkout" && req.remote
        ? `Check out ${req.remote.remote}/${req.remote.name}${req.target !== req.remote.name ? ` as ${req.target}` : ""}`
        : `Switch to ${req.target}`,
  );
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && onCancel()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title}>
    <h3>{title}</h3>
    {#if showOptions}
    <p class="sub"><code>{req.current}</code> has uncommitted changes.</p>
    <ul class="files">
      {#each req.files as f (f.path)}
        <li><span class="st {f.status}">{f.status}</span> <span class="path">{f.path}</span></li>
      {/each}
    </ul>
    <label class="opt" class:on={mode === "stash"}>
      <input type="radio" name="sw" checked={mode === "stash"} onchange={() => (mode = "stash")} />
      <span><b>Stash changes</b><span class="d">Saved as “BranchKite: {req.current} before switch”.</span></span>
    </label>
    <label class="opt" class:on={mode === "bringAlong"}>
      <input type="radio" name="sw" checked={mode === "bringAlong"} onchange={() => (mode = "bringAlong")} />
      <span><b>Bring changes along</b><span class="d">Fails without touching anything if they conflict.</span></span>
    </label>
    {/if}
    {#if req.error}
      <div class="error" role="alert">
        <pre>{req.error.text}</pre>
        {#if req.error.stashed}<div>Your changes were stashed as <code>{req.error.stashed}</code>.</div>{/if}
      </div>
    {/if}
    <div class="actions">
      {#if showOptions}
        <button class="btn" onclick={onCancel}>Cancel</button>
        <button class="btn primary" bind:this={confirmBtn} onclick={() => onConfirm(mode)}>{verb}</button>
      {:else}
        <button class="btn primary" bind:this={confirmBtn} onclick={onCancel}>Close</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
    cursor: default;
  }
  .dialog {
    background: var(--window);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: var(--shadow);
    padding: 16px 18px;
    width: 440px;
    max-width: calc(100vw - 32px);
    display: flex;
    flex-direction: column;
    gap: 10px;
    user-select: text;
  }
  h3 {
    margin: 0;
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  .sub {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  code {
    font-family: ui-monospace, monospace;
    color: var(--text);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 7px;
    font-size: 12px;
    max-height: 140px;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .st {
    color: var(--muted);
    display: inline-block;
    min-width: 62px;
  }
  .st.untracked,
  .st.added {
    color: var(--green);
  }
  .st.deleted,
  .st.conflicted {
    color: var(--red);
  }
  .path {
    font-family: ui-monospace, monospace;
  }
  .opt {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 9px 12px;
    cursor: pointer;
    font-size: 12.5px;
  }
  .opt.on {
    border-color: var(--blue);
    background: var(--blue-bg);
  }
  .opt input {
    margin: 2px 0 0;
    accent-color: var(--blue);
  }
  .d {
    display: block;
    font-size: 11.5px;
    color: var(--muted);
  }
  .error {
    border: 1px solid var(--red);
    border-radius: 7px;
    padding: 6px 10px;
    font-size: 12px;
    color: var(--red);
  }
  .error pre {
    margin: 0;
    white-space: pre-wrap;
    font-family: ui-monospace, monospace;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 4px;
  }
  .btn {
    font: inherit;
    font-size: 12px;
    padding: 4px 12px;
    border-radius: 6px;
    border: 1px solid var(--border-strong);
    background: var(--card);
    color: var(--text);
    cursor: pointer;
  }
  .btn:hover {
    background: var(--card-hover);
  }
  .btn.primary {
    background: var(--blue);
    border-color: var(--blue);
    color: var(--card);
  }
</style>
