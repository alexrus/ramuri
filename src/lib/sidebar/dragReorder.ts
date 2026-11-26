import type { RepoId } from "../generated/RepoId";
import { hideMarker, indexAt, showMarker } from "./dropMarker";

export interface DragReorderParams {
  /** Ids of the reorderable section, in display order. */
  ids: () => RepoId[];
  /** `k` is the target index inside the section once `moved` is removed from it. */
  onDrop: (moved: RepoId, k: number) => void;
}

const THRESHOLD = 4;

/**
 * Pointer-only drag reorder for rows marked `data-repo-id`. Never uses HTML5 DnD
 * (`draggable` / `dragstart`), so Tauri's file-drop overlay does not fire.
 * `node` must be `position: relative` (the drop marker is absolutely positioned).
 */
export function dragReorder(node: HTMLElement, initial: DragReorderParams) {
  let params = initial;
  let movedId: RepoId | null = null;
  let startY = 0;
  let dragging = false;
  let k = 0;
  let captured: number | null = null;

  const rows = () => Array.from(node.querySelectorAll<HTMLElement>("[data-repo-id]"));

  const others = () => rows().filter((r) => Number(r.dataset.repoId) !== movedId);

  function targetIndex(y: number): number {
    return indexAt(others(), y);
  }

  function placeMarker() {
    showMarker(node, others(), k);
  }

  function cleanup() {
    if (captured !== null) {
      try {
        node.releasePointerCapture?.(captured);
      } catch {
        /* already released */
      }
      captured = null;
    }
    hideMarker(node);
    movedId = null;
    dragging = false;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", up);
    window.removeEventListener("pointercancel", cancel);
  }

  function down(e: PointerEvent) {
    if (e.button !== 0 && e.button !== undefined) return;
    const target = e.target as HTMLElement;
    if (target.closest("[data-no-drag], input, textarea")) return;
    const row = target.closest<HTMLElement>("[data-repo-id]");
    if (!row || !node.contains(row)) return;
    const id = Number(row.dataset.repoId);
    if (!params.ids().includes(id)) return;
    movedId = id;
    startY = e.clientY;
    dragging = false;
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", cancel);
  }

  function move(e: PointerEvent) {
    if (movedId === null) return;
    if (!dragging) {
      if (Math.abs(e.clientY - startY) < THRESHOLD) return;
      dragging = true;
      try {
        node.setPointerCapture?.(e.pointerId);
        captured = e.pointerId;
      } catch {
        /* pointer already gone */
      }
    }
    k = targetIndex(e.clientY);
    placeMarker();
  }

  function up(e: PointerEvent) {
    if (movedId === null) return;
    const id = movedId;
    const wasDragging = dragging;
    if (wasDragging) {
      k = targetIndex(e.clientY);
      // the click that follows a drag must not select the repo
      const swallow = (c: Event) => c.stopPropagation();
      node.addEventListener("click", swallow, { capture: true, once: true });
      setTimeout(() => node.removeEventListener("click", swallow, true), 0);
    }
    cleanup();
    if (wasDragging) params.onDrop(id, k);
  }

  function cancel() {
    cleanup();
  }

  node.addEventListener("pointerdown", down);
  return {
    update(next: DragReorderParams) {
      params = next;
    },
    destroy() {
      node.removeEventListener("pointerdown", down);
      cleanup();
    },
  };
}
