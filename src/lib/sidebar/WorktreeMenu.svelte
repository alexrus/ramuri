<script lang="ts">
  import BranchMenu from "./BranchMenu.svelte";

  type Id = "newTerminal" | "reveal" | "editor" | "remove" | "prune";

  let {
    folder,
    missing,
    removeBlocked = null,
    x,
    y,
    onPick,
    onClose,
  }: {
    folder: string;
    missing: boolean;
    /** Why Remove is disabled (`removeBlockedReason`), or null. */
    removeBlocked?: string | null;
    x: number;
    y: number;
    onPick: (id: Id) => void;
    onClose: () => void;
  } = $props();

  const items = $derived<{ id: Id; label: string; disabled?: boolean; tooltip?: string; separatorBefore?: boolean; danger?: boolean }[]>(
    missing
      ? [{ id: "prune", label: "Prune missing worktrees" }]
      : [
          { id: "newTerminal", label: "New terminal here" },
          { id: "reveal", label: "Reveal in Finder" },
          { id: "editor", label: "Open in editor" },
          {
            id: "remove",
            label: "Remove worktree…",
            separatorBefore: true,
            danger: true,
            ...(removeBlocked ? { disabled: true, tooltip: removeBlocked } : {}),
          },
        ],
  );
</script>

<BranchMenu title={folder} {items} {x} {y} {onPick} {onClose} />
