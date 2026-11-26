<script lang="ts">
  import BranchMenu from "./BranchMenu.svelte";

  type Id = "newTerminal" | "reveal" | "editor" | "remove" | "prune";

  let {
    folder,
    missing,
    x,
    y,
    onPick,
    onClose,
  }: {
    folder: string;
    missing: boolean;
    x: number;
    y: number;
    onPick: (id: Id) => void;
    onClose: () => void;
  } = $props();

  const items = $derived<{ id: Id; label: string }[]>(
    missing
      ? [{ id: "prune", label: "Prune missing worktrees" }]
      : [
          { id: "newTerminal", label: "New terminal here" },
          { id: "reveal", label: "Reveal in Finder" },
          { id: "editor", label: "Open in editor" },
          { id: "remove", label: "Remove worktree…" },
        ],
  );
</script>

<BranchMenu title={folder} {items} {x} {y} {onPick} {onClose} />
