import type { ComposeGroup } from "../generated/ComposeGroup";
import type { ContainerInfo } from "../generated/ContainerInfo";
import { ago } from "../remote/errorText";

export type HeaderButton = "start" | "restart" | "stop" | "unpause";
export type MenuItemId = "pause" | "recreate" | "rebuild" | "copyId" | "copyExec" | "remove";
export type MenuItem = { id: MenuItemId; disabled?: string };

/** Running, unhealthy and starting count as running (same rule as the core). */
export function isRunning(c: ContainerInfo): boolean {
  return c.state === "running" || c.state === "unhealthy" || c.state === "starting";
}

/** Header buttons: Start when not running, else Restart + Stop; Unpause replaces Stop when paused. */
export function headerButtons(c: ContainerInfo): HeaderButton[] {
  if (c.state === "paused") return ["restart", "unpause"];
  return isRunning(c) ? ["restart", "stop"] : ["start"];
}

/**
 * True when the image looks locally built by compose: `<project>-<service>`
 * (or the older `<project>_<service>`); mirrors the core's `can_rebuild`.
 */
export function canRebuild(c: ContainerInfo, project: string): boolean {
  const svc = c.key.service;
  return c.image.startsWith(`${project}-${svc}`) || c.image.startsWith(`${project}_${svc}`);
}

/** Why Shell is disabled, or `undefined` when the container runs (paused counts as not running). */
export function shellDisabled(c: ContainerInfo): string | undefined {
  return isRunning(c) ? undefined : "Container is not running";
}

/** The ⋯ menu, in display order; `disabled` is the tooltip of a disabled item. */
export function menuItems(c: ContainerInfo, group: ComposeGroup): MenuItem[] {
  const running = isRunning(c);
  const missing = group.configFilesMissing ? `Compose file not found: ${group.configFilesMissing}` : undefined;
  const items: MenuItem[] = [];
  if (running) items.push({ id: "pause" });
  items.push(missing ? { id: "recreate", disabled: missing } : { id: "recreate" });
  if (canRebuild(c, group.project)) items.push(missing ? { id: "rebuild", disabled: missing } : { id: "rebuild" });
  items.push({ id: "copyId" }, { id: "copyExec" }, { id: "remove" });
  return items;
}

/** `docker exec` command for the clipboard. */
export function execCommand(c: ContainerInfo): string {
  return `docker exec -it ${c.name} sh`;
}

function uptime(startedAt: string, now: number): string {
  const s = Math.max(0, Math.floor((now - Date.parse(startedAt)) / 1000));
  if (s < 60) return `up ${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `up ${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `up ${h}h ${m % 60}m`;
  return `up ${Math.floor(h / 24)}d ${h % 24}h`;
}

/** `up 2h 14m` while it runs (or is paused), `stopped 6 min ago` after; empty without a time. */
export function since(c: ContainerInfo, now: number): string {
  if (isRunning(c) || c.state === "paused") return c.startedAt ? uptime(c.startedAt, now) : "";
  return c.finishedAt ? `stopped ${ago(c.finishedAt, now)}` : "";
}
