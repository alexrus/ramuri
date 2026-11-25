<script lang="ts">
  import { OPERATION_TIP } from "../sidebar/switchFlow";
  import { checkoutCommand } from "./checkoutName";
  import type { Row } from "./rows";

  let {
    row,
    localName,
    operationBusy,
    onSwitch,
    onDelete,
    onCheckout,
  }: {
    row: Row;
    /** Local branch a Checkout of this (remote-only) row would create. */
    localName: string;
    operationBusy: boolean;
    onSwitch: () => void;
    onDelete: () => void;
    onCheckout: () => void;
  } = $props();
</script>

{#if row.group === "remote"}
  <button
    class="act"
    disabled={operationBusy}
    title={operationBusy ? OPERATION_TIP : checkoutCommand(localName, row.remote ?? "", row.name)}
    onclick={onCheckout}>Checkout</button
  >
{:else if row.isHead}
  <button class="act" disabled>Current</button>
{:else}
  <button class="act" disabled={operationBusy} title={operationBusy ? OPERATION_TIP : undefined} onclick={onSwitch}
    >Switch</button
  >
  {#if !row.isBase}<button class="act danger" onclick={onDelete}>Delete</button>{/if}
{/if}

<style>
  .act { font: inherit; font-size: 11.5px; padding: 2px 9px; border-radius: 5px; border: 1px solid var(--border-strong); background: var(--card); color: var(--text); cursor: pointer; }
  .act:hover:not(:disabled) { background: var(--card-hover); }
  .act:disabled { color: var(--faint); cursor: default; }
  .danger { color: var(--red); }
</style>
