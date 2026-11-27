import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";

export type ContainerIcon = "box" | "boxX" | "warn" | "spin" | "pause";
export type ContainerTone = "running" | "warn" | "busy" | "muted" | "stopped" | "error";

/** What a sidebar container row shows: icon, tone, label text and the hover title. */
export function containerRowView(c: ContainerInfo): {
  icon: ContainerIcon;
  tone: ContainerTone;
  text: string;
  title: string;
} {
  let icon: ContainerIcon;
  let tone: ContainerTone;
  let text: string;
  switch (c.state) {
    case "running":
      icon = "box";
      tone = "running";
      text = c.display;
      break;
    case "unhealthy":
      icon = "warn";
      tone = "warn";
      text = `${c.display} · unhealthy`;
      break;
    case "starting":
      icon = "spin";
      tone = "busy";
      text = `${c.display} · ${c.health === "starting" ? "starting" : "restarting"}`;
      break;
    case "paused":
      icon = "pause";
      tone = "muted";
      text = `${c.display} · paused`;
      break;
    case "stopped":
      icon = "box";
      tone = "stopped";
      text = `${c.display} · stopped`;
      break;
    case "error":
      icon = "boxX";
      tone = "error";
      text = `${c.display} · exited${c.exitCode !== null ? ` ${c.exitCode}` : ""}`;
      break;
  }
  return { icon, tone, text, title: `${c.name} — ${text}` };
}

/** State pill of a container in the docker panels: text and color. */
export function statePill(c: ContainerInfo): { text: string; tone: "green" | "yellow" | "grey" | "red" } {
  switch (c.state) {
    case "running":
      return { text: "running", tone: "green" };
    case "unhealthy":
    case "starting":
      return { text: c.state, tone: "yellow" };
    case "paused":
    case "stopped":
      return { text: c.state, tone: "grey" };
    case "error":
      return { text: c.exitCode !== null ? `exited ${c.exitCode}` : "exited", tone: "red" };
  }
}

/** Group row icon tone and the count label: `running/total`, `not created` or `invalid compose`. */
export function groupRowView(g: ComposeGroup): { tone: ComposeGroup["tone"] | "notCreated" | "invalid"; count: string } {
  if (g.configError !== null) return { tone: "invalid", count: "invalid compose" };
  if (g.notCreated) return { tone: "notCreated", count: "not created" };
  return { tone: g.tone, count: `${g.running}/${g.containers.length}` };
}

/**
 * Short label of a failed `compose config`: its first non-empty line that is not a warning
 * (`WARN…` or `level=warning`), else its first non-empty line.
 */
export function configErrorSummary(err: string): string {
  const lines = err
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l !== "");
  return lines.find((l) => !l.startsWith("WARN") && !l.includes("level=warning")) ?? lines[0] ?? "";
}
