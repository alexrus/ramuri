import { listContainers, on } from "../ipc";
import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";
import type { ContainerKey } from "../generated/ContainerKey";
import type { ContainerList } from "../generated/ContainerList";
import type { RepoId } from "../generated/RepoId";

let current = $state<ContainerList>({ rev: 0, groups: [] });

/** Listeners called after the store applies a list (selection re-resolve). */
const subscribers = new Set<() => void>();
export function onContainersChanged(fn: () => void): () => void {
  subscribers.add(fn);
  return () => subscribers.delete(fn);
}

/** Keeps the newest list: anything with `rev` at or below the held one is stale. */
function apply(list: ContainerList) {
  if (list.rev > current.rev) {
    current = list;
    subscribers.forEach((fn) => fn());
  }
}

/** Listen first, then fetch: an event landing before `list_containers` resolves wins. */
export async function initContainers(): Promise<void> {
  await on("containers-changed", apply);
  apply(await listContainers());
}

/** The repo's compose groups, in the order the core sends them (by project). */
export function groupsFor(repoId: RepoId): ComposeGroup[] {
  return current.groups.filter((g) => g.repoId === repoId);
}

export function groupBy(repoId: RepoId, project: string): ComposeGroup | null {
  return current.groups.find((g) => g.repoId === repoId && g.project === project) ?? null;
}

export function containerByKey(repoId: RepoId, key: ContainerKey): ContainerInfo | null {
  const g = groupBy(repoId, key.project);
  return (
    g?.containers.find((c) => c.key.service === key.service && c.key.number === key.number) ?? null
  );
}

/** Running containers as `<display> (<project>)`, the same format the core uses in dialogs. */
export function runningContainerLabels(repoId: RepoId): string[] {
  return groupsFor(repoId).flatMap((g) =>
    g.containers
      .filter((c) => c.state === "running" || c.state === "unhealthy" || c.state === "starting")
      .map((c) => `${c.display} (${g.project})`),
  );
}
