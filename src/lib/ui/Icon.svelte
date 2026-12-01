<script lang="ts">
  import { PATHS, type IconName } from "./icons";

  let { name, class: className = "" }: { name: IconName; class?: string } =
    $props();
</script>

<svg class="i {className}" viewBox="0 0 24 24" aria-hidden="true">
  {@html PATHS[name]}
</svg>

<style>
  .i {
    width: 14px;
    height: 14px;
    flex: none;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
