import type { FetchFailure } from "../generated/FetchFailure";
import type { LastFetch } from "../generated/LastFetch";
import type { OpError } from "../generated/OpError";

export type ErrorAction = "details" | "retry" | "pull" | "stash" | "conflict" | "none";

export function errorAction(e: OpError): ErrorAction {
  switch (e.kind) {
    case "auth":
    case "other":
      return "details";
    case "network":
      return "retry";
    case "rejected":
      return "pull";
    case "localChanges":
      return "stash";
    case "conflicts":
      return "conflict";
    case "diverged":
      return "none";
  }
}

export function ago(at: string, now: number): string {
  const t = Date.parse(at);
  if (Number.isNaN(t)) return "—";
  const min = Math.floor((now - t) / 60_000);
  if (!(min >= 1)) return "just now";
  if (min < 60) return `${min} min ago`;
  const h = Math.floor(min / 60);
  return h < 24 ? `${h} h ago` : `${Math.floor(h / 24)} d ago`;
}

function bannerReason(e: FetchFailure): string {
  // Other: git's raw text; the banner keeps one line, Details has the rest.
  const msg =
    e.kind === "other" ? (e.message.split("\n").find((l) => l.trim() !== "")?.trim() ?? e.message) : e.message;
  return e.remote ? `${e.remote}: ${msg}` : msg;
}

export function fetchBannerText(lf: LastFetch, now: number): string {
  const head = lf.auto ? "Auto-fetch failed" : "Fetch failed";
  const reason = lf.error ? `${bannerReason(lf.error)} · ` : "";
  return `${head} · ${reason}${ago(lf.at, now)}`;
}
