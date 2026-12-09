import { mount, unmount } from "svelte";
import { closeTab, dirtyAll, discardAll, filesView, hasUnsaved, save, saveAll } from "../stores/files.svelte";
import { sameSelection, type Selection } from "../stores/selection-logic";
import { backdropSelection, selection } from "../stores/selection.svelte";
import UnsavedDialog from "./UnsavedDialog.svelte";

export type UnsavedAnswer = "save" | "discard" | "cancel";

let open = false;

/** Shows "Unsaved changes" listing `paths` until the user answers; one at a time (a second call is a cancel). */
export function askUnsaved(paths: string[]): Promise<UnsavedAnswer> {
  if (open) return Promise.resolve("cancel");
  open = true;
  return new Promise((resolve) => {
    const dialog = mount(UnsavedDialog, {
      target: document.body,
      props: {
        paths,
        onAnswer(a: UnsavedAnswer) {
          open = false;
          void unmount(dialog);
          resolve(a);
        },
      },
    });
  });
}

/** Every dirty path (Save / Discard act on all of them); prefixed by the source name when several sources have some. */
function unsavedLabels(): string[] {
  const dirty = dirtyAll();
  if (new Set(dirty.map((d) => d.source)).size < 2) return dirty.map((d) => d.path);
  const name = (id: number) => selection.repos.find((r) => r.id === id)?.name ?? String(id);
  return dirty.map((d) => `${name(d.source)}: ${d.path}`);
}

let asking = false;

/** May the app leave the Files view for `next`? Asks (once at a time) when edits are unsaved. */
export async function guardLeave(next: Selection): Promise<boolean> {
  // the All branches modal keeps the Files panel behind it
  if (!hasUnsaved() || next.kind === "allBranches" || sameSelection(next, backdropSelection())) return true;
  // a second leave while the dialog is open must not slip past it
  if (asking) return false;
  asking = true;
  try {
    const a = await askUnsaved(unsavedLabels());
    if (a === "save") return await saveAll();
    if (a === "discard") discardAll();
    return a === "discard";
  } finally {
    asking = false;
  }
}

/** The tab ×: a dirty tab asks for its one file first. */
export async function closeTabAsking(path: string): Promise<void> {
  if (!filesView.dirtyPaths.has(path)) return closeTab(path);
  const a = await askUnsaved([path]);
  if (a === "discard" || (a === "save" && (await save(path)) === "saved")) closeTab(path);
}
