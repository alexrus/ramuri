import { open } from "@tauri-apps/plugin-dialog";
import type { RepoId } from "../generated/RepoId";
import { locateRepo, rescanRepo } from "../ipc";

/** Locate / Retry for a repo that can't be read, shared by the sidebar card and Repo details. */
export interface RepoRecovery {
  readonly failure: string | null;
  locate(): Promise<void>;
  retry(): Promise<void>;
  clear(): void;
  fail(e: unknown): void;
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String((e as { message?: string })?.message ?? e));

export function repoRecovery(repoId: () => RepoId): RepoRecovery {
  let failure = $state<string | null>(null);
  const run = async (op: () => Promise<unknown>) => {
    failure = null;
    try {
      await op();
    } catch (e) {
      failure = msg(e);
    }
  };
  return {
    get failure() {
      return failure;
    },
    locate: () =>
      run(async () => {
        const picked = await open({ directory: true, multiple: false });
        if (typeof picked === "string") await locateRepo(repoId(), picked);
      }),
    retry: () => run(() => rescanRepo(repoId())),
    clear: () => {
      failure = null;
    },
    fail: (e) => {
      failure = msg(e);
    },
  };
}
