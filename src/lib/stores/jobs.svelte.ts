import { SvelteSet } from "svelte/reactivity";
import { on } from "../ipc";
import type { JobKind } from "../generated/JobKind";
import type { RepoId } from "../generated/RepoId";

/** Running job ids per repo. */
const running = new Map<RepoId, SvelteSet<number>>();
let version = $state(0);
type JobInfo = { repoId: RepoId; kind: JobKind; auto: boolean; progress: string | null };
const info = new Map<number, JobInfo>();

export const jobs = {
  /** A git job of the repo is running. */
  busy(repoId: RepoId): boolean {
    void version;
    return (running.get(repoId)?.size ?? 0) > 0;
  },
  /** The running job of this kind, with its last progress line. */
  running(
    repoId: RepoId,
    kind: JobKind,
  ): { jobId: number; auto: boolean; progress: string | null } | null {
    void version;
    for (const [jobId, j] of info) {
      if (j.repoId === repoId && j.kind === kind) return { jobId, auto: j.auto, progress: j.progress };
    }
    return null;
  },
};

export async function initJobs(): Promise<void> {
  await on("git-job", (e) => {
    let set = running.get(e.repoId);
    if (e.phase.kind === "started") {
      if (!set) running.set(e.repoId, (set = new SvelteSet()));
      set.add(e.jobId);
      info.set(e.jobId, { repoId: e.repoId, kind: e.kind, auto: e.auto, progress: null });
    } else if (e.phase.kind === "progress") {
      const j = info.get(e.jobId);
      if (!j) return;
      j.progress = e.phase.line;
    } else if (e.phase.kind === "finished") {
      set?.delete(e.jobId);
      info.delete(e.jobId);
    } else return;
    version++;
  });
}
