import { Channel } from "@tauri-apps/api/core";
import { SvelteMap } from "svelte/reactivity";
import type { ContainerAction } from "../generated/ContainerAction";
import type { ContainerKey } from "../generated/ContainerKey";
import type { GroupAction } from "../generated/GroupAction";
import type { RepoId } from "../generated/RepoId";
import { parseFrame } from "../terminals/frames";

/** Where an action runs: one container or one compose group. */
export type OpScope = `container:${RepoId}:${string}` | `group:${RepoId}:${string}`;
export type OpAction = ContainerAction | GroupAction;
/** `message` is the first stderr line (the toast); `detail` the whole error text. */
export type OpError = { message: string; detail: string };

export const containerScope = (repoId: RepoId, key: ContainerKey): OpScope =>
  `container:${repoId}:${key.project}/${key.service}/${key.number}`;
export const groupScope = (repoId: RepoId, project: string): OpScope => `group:${repoId}:${project}`;

const running = new SvelteMap<OpScope, OpAction>();
const errors = new SvelteMap<OpScope, OpError>();

/** The core rejects with `docker failed (exit N): <stderr>`; the toast shows the first stderr line. */
export function opError(e: unknown): OpError {
  const detail = e instanceof Error ? e.message : String(e);
  const stderr = detail.replace(/^docker failed(?: \(exit -?\d+\))?: /, "");
  const message = stderr.split(/\r?\n/).find((l) => l.trim() !== "")?.trim() ?? detail;
  return { message, detail };
}

export const dockerOps = {
  /** The action running in `scope`, if any. */
  running(scope: OpScope): OpAction | null {
    return running.get(scope) ?? null;
  },
  error(scope: OpScope): OpError | null {
    return errors.get(scope) ?? null;
  },
  dismiss(scope: OpScope): void {
    errors.delete(scope);
  },
  /** Shows a failure of something that is not an action (e.g. a shell). */
  fail(scope: OpScope, e: unknown): OpError {
    const err = opError(e);
    errors.set(scope, err);
    return err;
  },
  /**
   * Runs `fn` as `action` of `scope` unless one already runs there. Resolves
   * with the failure (also kept for the toast), or `null` on success.
   */
  async run(scope: OpScope, action: OpAction, fn: () => Promise<void>): Promise<OpError | null> {
    if (running.has(scope)) return null;
    errors.delete(scope);
    running.set(scope, action);
    try {
      await fn();
      return null;
    } catch (e) {
      return this.fail(scope, e);
    } finally {
      running.delete(scope);
    }
  },
};

const ANSI = /\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07/g;

/**
 * Text of an action's output as lines (ANSI stripped, `\r` treated as a line
 * break) for `ActionOutput`; `channel()` decodes the core's output frames into it.
 */
export class ActionLog {
  /** Complete lines, then the line still being written (if any). */
  lines = $state<string[]>([]);
  /** The panel shows the strip once a streamed action starts or an action fails. */
  shown = $state(false);
  /** The strip is expanded; opened when a streamed action starts or an action fails. */
  open = $state(false);
  private done: string[] = [];
  private partial = "";

  /** A channel to pass to `container_action` / `group_action`; its frames land here. */
  channel(): Channel<ArrayBuffer> {
    const ch = new Channel<ArrayBuffer>();
    const decoder = new TextDecoder();
    ch.onmessage = (msg) => {
      try {
        const f = parseFrame(msg);
        if (f !== "resync") this.append(decoder.decode(f.bytes, { stream: true }));
      } catch (e) {
        console.error("bad action output frame", e);
      }
    };
    return ch;
  }

  append(text: string): void {
    const parts = (this.partial + text).replace(ANSI, "").split(/\r\n|\r|\n/);
    this.partial = parts.pop() ?? "";
    this.done.push(...parts);
    this.lines = this.partial === "" ? [...this.done] : [...this.done, this.partial];
  }
}

const logs = new Map<OpScope, ActionLog>();

/**
 * The action output of a group panel's `scope`. Module state, so the strip survives the switch
 * between the not-created and the real group panel; `ComposeGroupDetail` drops it when the panel
 * for that scope is left.
 */
export function actionLog(scope: OpScope): ActionLog {
  let log = logs.get(scope);
  if (!log) {
    log = new ActionLog();
    logs.set(scope, log);
  }
  return log;
}

/** Forgets the output of `scope`; the next `actionLog(scope)` starts empty. */
export function dropActionLog(scope: OpScope): void {
  logs.delete(scope);
}

/**
 * Runs a panel action in `scope`. A streamed action gets a channel into `output`
 * and shows the strip expanded; a failure shows it expanded with the full error (after `prefix`).
 */
export async function runAction(
  scope: OpScope,
  action: OpAction,
  output: ActionLog,
  stream: boolean,
  fn: (channel?: Channel<ArrayBuffer>) => Promise<void>,
  prefix = "",
): Promise<void> {
  if (stream) output.shown = output.open = true;
  const channel = stream ? output.channel() : undefined;
  const err = await dockerOps.run(scope, action, () => fn(channel));
  if (err) {
    output.shown = output.open = true;
    output.append(`${prefix}${err.detail}\n`);
  }
}

/**
 * Runs something that is not an action (e.g. a shell); a failure is logged as `what` and toasted in
 * `scope`. Clears an earlier error first; resolves with this attempt's failure, or `null`.
 */
export async function attempt(scope: OpScope, what: string, fn: () => Promise<void>): Promise<OpError | null> {
  dockerOps.dismiss(scope);
  try {
    await fn();
    return null;
  } catch (e) {
    console.error(`${what} failed`, e);
    return dockerOps.fail(scope, e);
  }
}
