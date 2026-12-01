<script lang="ts">
  // Test-only harness for Dialog.test.ts: a Cancel and a Confirm button driven by the DialogApi.
  import Dialog from "./Dialog.svelte";

  let {
    label = "Remove shop",
    onCancel,
    fn,
    busy = false,
    withMenu = false,
  }: {
    label?: string;
    onCancel: () => void;
    fn: () => unknown;
    busy?: boolean;
    withMenu?: boolean;
  } = $props();
</script>

<Dialog {label} {onCancel} {busy}>
  {#snippet children(api)}
    <button type="button" disabled={api.busy} onclick={onCancel}>Cancel</button>
    <button type="button" disabled={api.busy} onclick={() => api.run(fn)}>Confirm</button>
    {#if withMenu}
      <div role="menu">menu</div>
    {/if}
  {/snippet}
</Dialog>
