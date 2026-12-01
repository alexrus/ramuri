<script lang="ts">
  // Shared modal on the native <dialog>: showModal() on mount, close() on destroy.
  // Escape is routed through `cancel` (always prevented) so the consumer decides via onCancel.
  import { onMount, type Snippet } from "svelte";
  import type { DialogApi } from "./dialog";
  import type { OpError } from "../generated/OpError";

  let {
    label,
    onCancel,
    busy = false,
    children,
  }: {
    label: string;
    onCancel: () => void;
    busy?: boolean;
    children: Snippet<[DialogApi]>;
  } = $props();

  let el: HTMLDialogElement;
  let running = $state(false);
  let error = $state<string | null>(null);

  const isBusy = () => running || busy;

  function errorText(e: unknown): string {
    if (typeof e === "object" && e !== null && "kind" in e) {
      return (e as OpError).message;
    }
    return String(e);
  }

  const api: DialogApi = {
    get error() {
      return error;
    },
    get busy() {
      return isBusy();
    },
    async run(fn) {
      if (isBusy()) return false;
      error = null;
      running = true;
      try {
        await fn();
        return true;
      } catch (e) {
        error = errorText(e);
        return false;
      } finally {
        running = false;
      }
    },
  };

  function oncancel(e: Event) {
    e.preventDefault();
    if (isBusy()) return;
    // An open menu inside the dialog handles Escape itself.
    if (el.querySelector('[role="menu"]')) return;
    onCancel();
  }

  // The browser can close the dialog without a `cancel` event (Chromium: a second Escape
  // without user activation). While mounted, reopen it if busy so the action and its error
  // are not lost; otherwise treat it as a cancel. Our own close() on destroy is ignored.
  let mounted = false;

  function onclose() {
    if (!mounted) return;
    // Busy, or an open menu inside: keep the dialog, like a cancel the menu handles itself.
    if (isBusy() || el.querySelector('[role="menu"]')) {
      if (!el.open) el.showModal();
      return;
    }
    onCancel();
  }

  onMount(() => {
    el.showModal();
    mounted = true;
    return () => {
      mounted = false;
      if (el.open) el.close();
    };
  });
</script>

<dialog bind:this={el} class="dlg" data-no-drag aria-label={label} {oncancel} {onclose}>
  {@render children(api)}
</dialog>

<style>
  .dlg {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    cursor: default;
    max-width: none;
    max-height: none;
    overflow: visible;
  }
  .dlg::backdrop { background: rgba(0, 0, 0, 0.35); }
</style>
