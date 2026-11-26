<script lang="ts">
  let { message }: { message: string } = $props();
</script>

<main class="fatal selectable" role="alert">
  <p class="message">{message}</p>
  <p class="hint">
    Ramuri needs Git. Install the Xcode Command Line Tools (<code>xcode-select --install</code>) and restart.
  </p>
</main>

<style>
  .fatal { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 24px; text-align: center; }
  .message { color: var(--red); margin: 0; }
  .hint { color: var(--muted); margin: 0; }
  code { font-family: "SF Mono", ui-monospace, Menlo, monospace; }
</style>
