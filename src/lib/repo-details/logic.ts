import type { LastFetch } from "../generated/LastFetch";
import type { RemoteInfo } from "../generated/RemoteInfo";
import type { RepoData } from "../generated/RepoData";
import { ago } from "../remote/errorText";

/** The GitHub page to open for the repo: `origin`'s when it is a GitHub remote, else the first GitHub remote's. */
export function githubRemoteUrl(remotes: RemoteInfo[] | null | undefined): string | null {
  if (!remotes) return null;
  const origin = remotes.find((r) => r.name === "origin")?.githubUrl;
  return origin ?? remotes.find((r) => r.githubUrl)?.githubUrl ?? null;
}

/** Binary units shown as KB / MB / GB: whole KB below 1 MiB, one decimal below 10, then whole. */
export function formatSize(bytes: number): string {
  const KB = 1024;
  const kb = Math.round(bytes / KB);
  if (kb < KB) return `${kb} KB`;
  const units = ["MB", "GB"];
  let value = bytes / (KB * KB);
  let i = 0;
  // Promote when rounding would show 1024 of the current unit.
  while (i < units.length - 1 && (value < 10 ? Number(value.toFixed(1)) : Math.round(value)) >= KB) {
    value /= KB;
    i++;
  }
  const text = value < 10 ? value.toFixed(1).replace(/\.0$/, "") : String(Math.round(value));
  return `${text} ${units[i]}`;
}

/** Versioned results: an older answer never replaces a newer one. */
export function keepNewer<T extends { version: number }>(held: T | null, incoming: T): T {
  return held && incoming.version < held.version ? held : incoming;
}

/** Tip SHA of the local branch named by `base`; null without one. */
export function baseTip(data: RepoData | null | undefined): string | null {
  const name = data?.base?.name;
  if (!data || !name) return null;
  return data.localBranches.find((b) => b.name === name)?.tipSha ?? null;
}

export function fetchedLabel(lf: LastFetch | null | undefined, now: number): string {
  return lf ? `Fetched ${ago(lf.at, now)}` : "Never fetched";
}
