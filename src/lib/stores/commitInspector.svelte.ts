import { getCommit, getCommitFileDiff } from "../ipc";
import type { CommitFile } from "../generated/CommitFile";
import type { CommitInfo } from "../generated/CommitInfo";
import type { FileDiff } from "../generated/FileDiff";
import type { RepoId } from "../generated/RepoId";
import { groupFiles, viewSettings, type FileGroupView } from "../branch-view/changes";
import { settings } from "./settings.svelte";

/** Where the inspector reads from: `key` is the owner's current branch / tree key. */
export type InspectorScope = () => { repoId: RepoId; key: string } | null;

const msg = (e: unknown) => (e instanceof Error ? e.message : typeof e === "string" ? e : JSON.stringify(e));

/**
 * One commit selection (details + file diff). A result that arrives after the
 * scope key changed, or after a newer request, is dropped.
 */
export class CommitInspector {
  #scope: InspectorScope;
  #selectedCommit = $state<string | null>(null);
  #info = $state<CommitInfo | null>(null);
  #detailsError = $state<string | null>(null);
  #selectedFile = $state<string | null>(null);
  /** Group header toggles of the open commit; cleared for every commit opened. */
  #toggledGroups = $state(new Map<string, boolean>());
  /** Group names as of the request: `CommitFile.group` indexes this list, not later settings. */
  #groupNames: string[] = [];
  #diff = $state<FileDiff | null>(null);
  #diffError = $state<string | null>(null);
  #loadingDiff = $state(false);
  #diffFull = false;
  #gen = 0;
  #diffGen = 0;

  constructor(scope: InspectorScope) {
    this.#scope = scope;
  }

  get selectedCommit() {
    return this.#selectedCommit;
  }
  get info() {
    return this.#info;
  }
  get detailsError() {
    return this.#detailsError;
  }
  get selectedFile() {
    return this.#selectedFile;
  }
  get diff() {
    return this.#diff;
  }
  get diffError() {
    return this.#diffError;
  }
  get loadingDiff() {
    return this.#loadingDiff;
  }

  #key() {
    return this.#scope()?.key ?? "";
  }

  /** Drops every in-flight result without touching the shown state; `resume` asks again. */
  invalidate(): void {
    this.#gen++;
    this.#diffGen++;
    // the dropped diff request can no longer clear it
    this.#loadingDiff = false;
  }

  /** Asks again for the details / diff of the kept selection whose result was dropped. */
  resume(): void {
    if (!this.#scope()) return;
    const sha = this.#selectedCommit;
    if (sha !== null && this.#info === null && this.#detailsError === null) {
      void this.#loadDetails(sha);
      return;
    }
    if (this.#selectedFile !== null && this.#diff === null && this.#diffError === null) void this.#loadDiff();
  }

  reset(): void {
    this.#gen++;
    this.#diffGen++;
    this.#selectedCommit = null;
    this.#info = null;
    this.#detailsError = null;
    this.#selectedFile = null;
    this.#toggledGroups = new Map();
    this.#groupNames = [];
    this.#diff = null;
    this.#diffError = null;
    this.#loadingDiff = false;
    this.#diffFull = false;
  }

  /** The open commit's files by settings group, collapsed like the Changes tab. */
  groups(): FileGroupView<CommitFile>[] {
    const vs = viewSettings(settings.value);
    return groupFiles(this.#info?.files ?? [], this.#groupNames, vs.threshold, this.#toggledGroups, "commit");
  }

  toggleGroup(key: string, collapsedNow: boolean): void {
    const next = new Map(this.#toggledGroups);
    next.set(key, !collapsedNow);
    this.#toggledGroups = next;
  }

  close(): void {
    this.reset();
  }

  async select(sha: string): Promise<void> {
    const scope = this.#scope();
    if (!scope || this.#selectedCommit === sha) return;
    this.reset();
    this.#selectedCommit = sha;
    await this.#loadDetails(sha);
  }

  async #loadDetails(sha: string): Promise<void> {
    const scope = this.#scope();
    if (!scope) return;
    const names = viewSettings(settings.value).groupNames;
    const gen = ++this.#gen;
    const key = this.#key();
    try {
      const info = await getCommit(scope.repoId, sha);
      if (gen !== this.#gen || key !== this.#key()) return;
      this.#groupNames = names;
      this.#info = info;
      // First file of the first expanded group, else the first file shown.
      const groups = this.groups();
      const first = (groups.find((g) => !g.collapsed) ?? groups[0])?.files[0];
      if (first) this.selectFile(first.path);
    } catch (e) {
      if (gen === this.#gen && key === this.#key()) this.#detailsError = msg(e);
    }
  }

  async #loadDiff() {
    const gen = ++this.#diffGen;
    const sha = this.#selectedCommit;
    const f = this.#info?.files.find((x) => x.path === this.#selectedFile);
    const scope = this.#scope();
    if (!scope || !sha || !f) {
      this.#diff = null;
      this.#diffError = null;
      this.#loadingDiff = false;
      return;
    }
    const key = this.#key();
    this.#loadingDiff = true;
    try {
      const d = await getCommitFileDiff(scope.repoId, sha, f.path, f.origPath, this.#diffFull);
      if (gen !== this.#diffGen || key !== this.#key()) return;
      this.#diff = d;
      this.#diffError = null;
    } catch (e) {
      if (gen !== this.#diffGen || key !== this.#key()) return;
      this.#diff = null;
      this.#diffError = msg(e);
    } finally {
      if (gen === this.#diffGen) this.#loadingDiff = false;
    }
  }

  selectFile(path: string): void {
    if (this.#selectedFile === path) return;
    this.#selectedFile = path;
    this.#diff = null;
    this.#diffFull = false;
    void this.#loadDiff();
  }

  retryDiff(): void {
    this.#diffError = null;
    void this.#loadDiff();
  }

  showFullDiff(): void {
    this.#diffFull = true;
    void this.#loadDiff();
  }
}
