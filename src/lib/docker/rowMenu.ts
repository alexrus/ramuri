import type { ContainerInfo } from "../generated/ContainerInfo";
import { isRunning, shellDisabled } from "./headerView";

/** Right-click menu of the sidebar Docker rows: reversible actions only (no remove / recreate / rebuild). */
export type ContainerMenuId = "start" | "stop" | "restart" | "pause" | "unpause" | "shell";
export type GroupMenuId = "start" | "stop" | "restart";
export type NotCreatedMenuId = "up" | "open";
/** Same shape as `BranchMenu`'s items. */
export type RowMenuItem<T> = { id: T; label: string; disabled?: boolean; tooltip?: string; separatorBefore?: boolean };

/** Same state rules as the panel header: Start when not running, Stop when running, Unpause when paused. */
export function containerMenuItems(c: ContainerInfo): RowMenuItem<ContainerMenuId>[] {
  const items: RowMenuItem<ContainerMenuId>[] = [];
  if (c.state === "paused") items.push({ id: "restart", label: "Restart" }, { id: "unpause", label: "Unpause" });
  else if (isRunning(c)) items.push({ id: "stop", label: "Stop" }, { id: "restart", label: "Restart" }, { id: "pause", label: "Pause" });
  else items.push({ id: "start", label: "Start" }, { id: "restart", label: "Restart" });
  const why = shellDisabled(c);
  items.push({ id: "shell", label: "Shell", separatorBefore: true, ...(why ? { disabled: true, tooltip: why } : {}) });
  return items;
}

export function groupMenuItems(): RowMenuItem<GroupMenuId>[] {
  return [
    { id: "start", label: "Start all" },
    { id: "stop", label: "Stop all" },
    { id: "restart", label: "Restart all" },
  ];
}

/** Not-created groups: Up creates, nothing else applies. */
export function notCreatedGroupMenuItems(): RowMenuItem<NotCreatedMenuId>[] {
  return [
    { id: "up", label: "Up" },
    { id: "open", label: "Open compose file" },
  ];
}
