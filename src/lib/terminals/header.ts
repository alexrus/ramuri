import type { TerminalInfo } from "../generated/TerminalInfo";

export interface TerminalHeaderView {
  /** `repo / <label or shell name>`. */
  title: string;
  /** `running · pid N`, `idle` or `exited N`. */
  status: string;
  tone: "running" | "idle" | "exited";
  /** Working directory, `~`-shortened; the repo root until known. */
  cwd: string;
  /** Something is in front and the shell lives. */
  canInterrupt: boolean;
  canClear: boolean;
}

/** `path` with a leading `home` (whole segments only) replaced by `~`. */
export function tildePath(path: string, home: string | null): string {
  if (!home) return path;
  const h = home.length > 1 ? home.replace(/\/+$/, "") : home;
  if (path === h) return "~";
  return path.startsWith(h + "/") ? "~" + path.slice(h.length) : path;
}

/** What the terminal panel header shows. */
export function terminalHeaderView(
  t: TerminalInfo,
  repoName: string,
  home: string | null,
  repoRoot: string,
): TerminalHeaderView {
  const dead = t.dead !== null;
  const running = !dead && t.running && t.foreground !== null;
  const name = running ? t.foreground!.label : t.shellName;
  return {
    title: `${repoName} / ${name}`,
    status: dead ? `exited ${t.dead}` : running ? `running · pid ${t.foreground!.pid}` : "idle",
    tone: dead ? "exited" : running ? "running" : "idle",
    cwd: tildePath(t.cwd ?? repoRoot, home),
    canInterrupt: t.foreground !== null && !dead,
    canClear: !dead,
  };
}
