<script lang="ts">
  import type { OpError } from "../generated/OpError";
  import type { RepoId } from "../generated/RepoId";
  import type { StashEntry } from "../generated/StashEntry";
  import { applyStash, dropStash } from "../ipc";
  import { ago } from "../remote/errorText";
  import { snapshots } from "../stores/snapshots.svelte";
  import { OPERATION_TIP } from "../sidebar/switchFlow";
  import { repoDetails } from "./store.svelte";

  let { repoId }: { repoId: RepoId } = $props();

  const stashes = $derived(repoDetails.state.stashes?.stashes ?? null);
  const unreadable = $derived.by(() => {
    const st = snapshots.get(repoId)?.status;
    return st?.kind === "error" && st.errorKind === "unreadable";
  });
  const blocked = $derived(unreadable || (snapshots.get(repoId)?.data?.operation.kind ?? "none") !== "none");
  const tip = $derived(unreadable ? "Repository can't be read" : OPERATION_TIP);
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 60_000);
    return () => clearInterval(t);
  });

  let errors = $state<Record<string, string>>({});
  let busy = $state<string | null>(null);
  let confirming = $state<StashEntry | null>(null);

  const text = (e: unknown): string =>
    (e as OpError)?.message ?? (e instanceof Error ? e.message : String(e));

  async function run(s: StashEntry, op: typeof applyStash): Promise<void> {
    errors = { ...errors, [s.sha]: "" };
    busy = s.sha;
    try {
      await op(repoId, s.index, s.sha);
    } catch (e) {
      errors = { ...errors, [s.sha]: text(e) };
    } finally {
      busy = null;
      repoDetails.reloadStashes();
    }
  }

  function drop(): void {
    const s = confirming;
    confirming = null;
    if (s) void run(s, dropStash);
  }

  const files = (n: number) => `${n} ${n === 1 ? "file" : "files"}`;
  const age = (at: number) => ago(new Date(at * 1000).toISOString(), now);
</script>

<div class="box">
  <div class="box-h">Stashes{stashes ? ` · ${stashes.length}` : ""}</div>
  <div class="box-b">
    {#if stashes === null}
      <div class="empty"><span class="skeleton"></span></div>
    {:else if stashes.length === 0}
      <div class="empty">No stashes</div>
    {:else}
      {#each stashes as s (s.sha)}
        <div class="stash">
          <span class="s1">{s.message}</span>
          <span class="s2"><span class="mono">stash@{`{${s.index}}`}</span>{s.branch ? ` · ${s.branch}` : ""} · {files(s.fileCount)} · {age(s.createdAt)}</span>
          <span class="acts">
            <button class="btn sm" disabled={blocked || busy !== null} title={blocked ? tip : undefined} onclick={() => run(s, applyStash)}>Apply</button>
            <button class="btn sm danger" disabled={blocked || busy !== null} title={blocked ? tip : undefined} onclick={() => (confirming = s)}>Drop</button>
          </span>
          {#if errors[s.sha]}<span class="err" role="alert">{errors[s.sha]}</span>{/if}
        </div>
      {/each}
    {/if}
  </div>
</div>

{#if confirming}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scrim" data-no-drag onkeydown={(e) => e.key === "Escape" && (confirming = null)}>
    <div class="dialog" role="dialog" aria-modal="true" aria-label="Drop stash">
      <p>Drop `{confirming.message}`? Its changes are lost.</p>
      <div class="actions">
        <button class="btn" onclick={() => (confirming = null)}>Cancel</button>
        <button class="btn danger-fill" onclick={drop}>Drop</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .box { background: var(--card); border: 1px solid var(--border); border-radius: 9px; }
  .box-h { padding: 10px 14px; border-bottom: 1px solid var(--border); font-size: 11px; letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted); font-weight: 600; }
  .box-b { padding: 6px 8px; }
  .empty { padding: 10px 6px; color: var(--muted); }
  .skeleton { display: inline-block; width: 120px; height: 14px; border-radius: 4px; background: var(--badge); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.45; } }
  .stash { display: grid; grid-template-columns: 1fr auto; gap: 2px 10px; padding: 8px 6px; border-radius: 6px; align-items: center; }
  .stash:hover { background: var(--card-hover); }
  .stash + .stash { border-top: 1px solid var(--border); }
  .s1 { font-weight: 500; overflow-wrap: anywhere; }
  .s2 { font-size: 11.5px; color: var(--muted); }
  .mono { font-family: ui-monospace, Menlo, monospace; }
  .acts { grid-column: 2; grid-row: 1 / span 2; display: flex; gap: 6px; opacity: 0; }
  .stash:hover .acts, .stash:focus-within .acts { opacity: 1; }
  .err { grid-column: 1 / -1; font-size: 12px; color: var(--red); }
  .btn { font: inherit; font-size: 12px; padding: 3px 10px; border-radius: 6px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .btn.sm { padding: 2px 8px; font-size: 11.5px; }
  .btn:hover:not(:disabled) { background: var(--card-hover); }
  .btn:disabled { opacity: 0.45; cursor: default; }
  .btn.danger { color: var(--red); }
  .btn.danger-fill { background: var(--red); border-color: var(--red); color: #fff; }
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); display: flex; align-items: center; justify-content: center; z-index: 100; }
  .dialog { background: var(--window); color: var(--text); border: 1px solid var(--border); border-radius: 10px; box-shadow: var(--shadow); padding: 16px 18px; width: 400px; max-width: calc(100vw - 32px); }
  .dialog p { margin: 0 0 12px; word-break: break-word; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
