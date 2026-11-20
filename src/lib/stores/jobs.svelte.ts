import { SvelteSet } from "svelte/reactivity";
import { on } from "../ipc";
import type { RepoId } from "../generated/RepoId";

/** Running job ids per repo. */
const running = new Map<RepoId, SvelteSet<number>>();
let version = $state(0);

export const jobs = {
  /** A git job of the repo is running. */
  busy(repoId: RepoId): boolean {
    void version;
    return (running.get(repoId)?.size ?? 0) > 0;
  },
};

export async function initJobs(): Promise<void> {
  await on("git-job", (e) => {
    let set = running.get(e.repoId);
    if (e.phase.kind === "started") {
      if (!set) running.set(e.repoId, (set = new SvelteSet()));
      set.add(e.jobId);
    } else if (e.phase.kind === "finished") {
      set?.delete(e.jobId);
    } else return;
    version++;
  });
}
