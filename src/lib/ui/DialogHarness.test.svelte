<script lang="ts">
  // Test-only harness for Dialog.test.ts: a Cancel and a Confirm button driven by the DialogApi.
  import Dialog from "./Dialog.svelte";

  let {
    label = "Remove shop",
    onCancel,
    fn,
    busy = false,
    withMenu = false,
    onResult,
  }: {
    label?: string;
    onCancel: () => void;
    fn: () => unknown;
    busy?: boolean;
    withMenu?: boolean;
    onResult?: (ok: boolean) => void;
  } = $props();
</script>

<Dialog {label} {onCancel} {busy}>
  {#snippet children(api)}
    {#if api.error}<p role="alert">{api.error}</p>{/if}
    <button type="button" disabled={api.busy} onclick={onCancel}>Cancel</button>
    <button type="button" disabled={api.busy} onclick={() => api.run(fn)}>Confirm</button>
    {#if onResult}
      <!-- Never disabled, so tests can call run() while busy and read its result. -->
      <button type="button" onclick={async () => onResult(await api.run(fn))}>Run anyway</button>
    {/if}
    {#if withMenu}
      <div role="menu">menu</div>
    {/if}
  {/snippet}
</Dialog>
