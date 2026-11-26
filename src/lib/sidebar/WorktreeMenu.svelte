<script lang="ts">
  import BranchMenu from "./BranchMenu.svelte";

  import type { MenuItem } from "./menu";

  type Id = "newTerminal" | "reveal" | "editor" | "openPr" | "createPr" | "remove" | "prune";

  let {
    folder,
    missing,
    pr = null,
    removeBlocked = null,
    x,
    y,
    onPick,
    onClose,
  }: {
    folder: string;
    missing: boolean;
    /** The worktree branch's PR item (`prItem`), or null when hidden. */
    pr?: MenuItem | null;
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
          ...(pr && (pr.id === "openPr" || pr.id === "createPr")
            ? [{ id: pr.id, label: pr.label, ...(pr.disabled ? { disabled: true, tooltip: pr.tooltip } : {}) }]
            : []),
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
