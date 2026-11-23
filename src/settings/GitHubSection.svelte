<script lang="ts">
  import { onMount } from "svelte";
  import { githubCheckAgain } from "../lib/ipc";
  import { githubAuth, githubHealth } from "../lib/stores/github.svelte";

  // Minute ticker so "N min ago" keeps moving.
  let now = $state(Date.now());
  onMount(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });

  const minAgo = (iso: string) => Math.max(0, Math.floor((now - new Date(iso).getTime()) / 60_000));
  const hhmm = (iso: string) => {
    const d = new Date(iso);
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  };

  const health = $derived(githubHealth.value);
  const line = $derived.by(() => {
    if (!health) return null;
    if (health.pausedUntil) return `Paused by GitHub's rate limit until ${hhmm(health.pausedUntil)}`;
    if (health.lastError) return `Last update failed: ${health.lastError.reason} · ${minAgo(health.lastError.at)} min ago`;
    if (health.lastSuccessAt) return `Last updated ${minAgo(health.lastSuccessAt)} min ago`;
    return null;
  });

  function copy(text: string) {
    try {
      navigator.clipboard.writeText(text).catch(() => {});
    } catch {
      // ignored on purpose
    }
  }

  async function checkAgain() {
    try {
      await githubCheckAgain();
    } catch {
      // the auth event reports the outcome
    }
  }
</script>

{#snippet cmd(text: string)}
  <code class="mono">{text}</code><button class="copy" type="button" aria-label={`Copy ${text}`} title="Copy" onclick={() => copy(text)}>⧉</button>
{/snippet}

<div class="field">
  {#if githubAuth.value.kind === "signedIn"}
    <span class="acct">
      <span class="avatar" aria-hidden="true">{githubAuth.value.login.slice(0, 2).toUpperCase()}</span>
      <span>
        <span class="k">{githubAuth.value.login}</span>
        {#if line}<div class="d">{line}</div>{/if}
      </span>
    </span>
    <span class="v muted">Managed by gh</span>
  {:else if githubAuth.value.kind === "ghMissing"}
    <span class="d">GitHub CLI (gh) not found. Install it with {@render cmd("brew install gh")}, then run {@render cmd("gh auth login")} in a terminal.</span>
    <button class="btn v" type="button" onclick={checkAgain}>Check again</button>
  {:else if githubAuth.value.kind === "signedOut"}
    <span class="d">gh is not signed in to github.com. Run {@render cmd("gh auth login")} in a terminal.</span>
    <button class="btn primary v" type="button" onclick={checkAgain}>Check again</button>
  {:else}
    <span class="d">GitHub rejected gh's token. Run {@render cmd("gh auth refresh")} or {@render cmd("gh auth login")} in a terminal.</span>
    <button class="btn primary v" type="button" onclick={checkAgain}>Check again</button>
  {/if}
</div>

<style>
  .field { display: grid; grid-template-columns: 1fr auto; gap: 4px 14px; align-items: center; padding: 10px 0; }
  .acct { display: flex; align-items: center; gap: 10px; }
  .avatar { width: 28px; height: 28px; border-radius: 50%; background: linear-gradient(135deg, #5b9bff, #8250df); color: #fff; display: grid; place-items: center; font-weight: 600; font-size: 12px; }
  .k { font-weight: 500; font-size: 12.5px; color: var(--text); }
  .d { font-size: 11.5px; color: var(--muted); }
  .v { grid-column: 2; }
  .muted { font-size: 12px; color: var(--muted); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; background: var(--card); border: 1px solid var(--border); border-radius: 4px; padding: 0 4px; color: var(--text); }
  .copy { font: inherit; font-size: 11px; margin-left: 2px; padding: 0 3px; border: none; background: none; color: var(--muted); cursor: pointer; }
  .copy:hover { color: var(--text); }
  .btn { font: inherit; font-size: 12px; padding: 4px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn.primary { background: var(--blue); border-color: var(--blue); color: #fff; }
</style>
