<script lang="ts">
  let {
    name,
    count,
    collapsed,
    onToggle,
  }: {
    name: string;
    count: number;
    collapsed: boolean;
    onToggle: () => void;
  } = $props();
</script>

<button class="gh" aria-expanded={!collapsed} onclick={onToggle}>
  <span class="chev" class:shut={collapsed}>▾</span>
  {name} · {count}
</button>

<style>
  .gh {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    border: 0;
    background: transparent;
    color: var(--muted, #888);
    font: inherit;
    font-size: 11px;
    font-weight: 600;
    padding: 3px 10px;
    text-align: left;
    cursor: pointer;
  }
  .chev { display: inline-block; transition: transform 0.1s; }
  .chev.shut { transform: rotate(-90deg); }
</style>
