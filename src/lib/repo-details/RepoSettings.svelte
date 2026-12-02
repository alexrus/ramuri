<script lang="ts">
  import type { RepoId } from "../generated/RepoId";
  import { patchRepoState, repoStates } from "../stores/repoStates.svelte";
  import { settings } from "../stores/settings.svelte";
  import { snapshots } from "../stores/snapshots.svelte";

  let { repoId, disabled = false }: { repoId: RepoId; disabled?: boolean } = $props();

  const data = $derived(snapshots.get(repoId)?.data);
  const repoState = $derived(repoStates.get(repoId));
  const interval = $derived(settings.value?.autoFetchIntervalMin ?? 0);
  let failure = $state<string | null>(null);

  const override = $derived(data?.base?.source.kind === "override" ? data.base.name : null);
  // Stored override whose branch is gone: the core fell back to Auto, but the user should see it.
  const stored = $derived(repoState?.baseOverride ?? null);
  const dangling = $derived(
    // No snapshot data (first scan failed, nothing cached): the branch list is unknown, not empty.
    data && stored !== null && !data.localBranches.some((b) => b.name === stored) ? stored : null,
  );
  const autoBase = $derived(data?.base?.source.kind === "auto" ? data.base.name : null);
  // Plan's call: while an override is active the auto-detected name is not exposed, so plain "Auto".
  const autoLabel = $derived(
    override !== null ? "Auto" : data?.base ? `Auto (${data.base.name})` : "Auto (none found)",
  );

  async function patch(p: unknown): Promise<void> {
    failure = null;
    try {
      await patchRepoState(repoId, p);
    } catch (e) {
      failure = e instanceof Error ? e.message : String((e as { message?: string })?.message ?? e);
    }
  }
</script>

<div class="box">
  <div class="box-h">Repository settings</div>
  <div class="box-b">
    <label class="field">
      <span>Base branch</span>
      <select
        aria-label="Base branch"
        value={override ?? dangling ?? "auto"}
        {disabled}
        onchange={(e) => {
          const v = e.currentTarget.value;
          void patch({ baseOverride: v === "auto" ? null : v });
        }}
      >
        <option value="auto">{autoLabel}</option>
        {#if dangling !== null}<option value={dangling}>{dangling} (not found)</option>{/if}
        {#each data?.localBranches ?? [] as b (b.name)}
          <option value={b.name}>{b.name}</option>
        {/each}
      </select>
    </label>
    <label class="field row">
      <input
        type="checkbox"
        aria-label="Auto-fetch"
        checked={interval > 0 && (repoState?.autoFetchEnabled ?? false)}
        disabled={disabled || interval === 0}
        onchange={(e) => void patch({ autoFetchEnabled: e.currentTarget.checked })}
      />
      <span>Auto-fetch</span>
    </label>
    {#if dangling !== null}
      <p class="hint">Branch not found · {autoBase !== null ? `using ${autoBase}` : "no base found"}</p>
    {/if}
    <p class="hint">{interval === 0 ? "Auto-fetch is off in Settings" : `Every ${interval} min while active (from Settings)`}</p>
    {#if disabled}<p class="hint">Can't change while the repository can't be read</p>{/if}
    {#if failure}<p class="fail" role="alert">{failure}</p>{/if}
  </div>
</div>

<style>
  .box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; }
  .box-h { padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .box-b { padding: 12px 14px; display: flex; flex-direction: column; gap: 8px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; }
  .field.row { flex-direction: row; align-items: center; gap: 8px; }
  select { font: inherit; font-size: 12px; padding: 3px 6px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); }
  .hint { margin: 0; font-size: 11.5px; color: var(--muted); }
  .fail { margin: 0; font-size: 12px; color: var(--red); overflow-wrap: anywhere; }
</style>
