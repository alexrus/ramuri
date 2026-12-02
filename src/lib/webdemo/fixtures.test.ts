import { describe, expect, it } from "vitest";
import {
  decode,
  encode,
  fixtureKey,
  READ_COMMANDS,
  stableIds,
  UI_STATE_COMMANDS,
  WRITE_COMMANDS,
  WRITE_RESULTS,
} from "./fixtures";

import IPC from "../ipc.ts?raw";

/** Every source file of the app, as text. */
const SOURCES = import.meta.glob<string>("/src/**/*.{ts,svelte}", { query: "?raw", import: "default", eager: true });

/** Every `invoke<T>("name"` in ipc.ts, with its return type. */
function invokes(): { name: string; ret: string }[] {
  const out: { name: string; ret: string }[] = [];
  for (const m of IPC.matchAll(/invoke(?:<([^(]*?)>)?\(\s*"([a-z_]+)"/g)) {
    out.push({ name: m[2], ret: (m[1] ?? "void").trim() });
  }
  return out;
}

describe("command classes", () => {
  it("every invoke in ipc.ts is classified exactly once", () => {
    const names = invokes().map((i) => i.name);
    expect(names.length).toBeGreaterThan(90);
    const bad = names.filter(
      (n) => [READ_COMMANDS, WRITE_COMMANDS, UI_STATE_COMMANDS].filter((s) => s.has(n)).length !== 1,
    );
    expect(bad).toEqual([]);
  });

  it("only ipc.ts invokes commands", () => {
    // The classes are checked against ipc.ts; a direct invoke elsewhere would slip past them.
    expect(Object.keys(SOURCES).length).toBeGreaterThan(100);
    const offenders = Object.entries(SOURCES)
      .filter(([f, text]) => !f.endsWith("/ipc.ts") && !f.endsWith(".test.ts") && !f.includes("/demo/") &&
        /\binvoke(<[^(]*?>)?\(\s*"/.test(text))
      .map(([f]) => f);
    expect(offenders).toEqual([]);
  });

  it("every non-void write has a no-op result", () => {
    const missing = invokes()
      .filter((i) => WRITE_COMMANDS.has(i.name) && i.ret !== "void")
      .map((i) => i.name)
      .filter((n) => !(n in WRITE_RESULTS));
    expect(missing).toEqual([]);
  });

  it("a disabled commit fails with the notice, so the typed message stays", () => {
    expect(WRITE_RESULTS.commit).toEqual({
      exitCode: 1, stdout: "", stderr: "Disabled in the live demo.", cancelled: false, timedOut: false,
    });
  });
});

describe("fixtureKey", () => {
  it("ignores argument order and channels", () => {
    expect(fixtureKey("get_commit", { sha: "a", repoId: 1 })).toBe(
      fixtureKey("get_commit", { repoId: 1, sha: "a", channel: {} }),
    );
  });

  it("drops job and stream ids", () => {
    expect(fixtureKey("x", { jobId: "j1", id: 4, repoId: 2 })).toBe(fixtureKey("x", { repoId: 2 }));
  });

  it("maps terminal ids to stable ones", () => {
    stableIds.clear();
    stableIds.set("abc", "t0");
    expect(fixtureKey("get_terminal_buffer", { terminalId: "abc" })).toContain('"t0"');
    stableIds.clear();
  });

  it("sorts nested object keys", () => {
    expect(fixtureKey("x", { key: { b: 1, a: 2 } })).toBe(fixtureKey("x", { key: { a: 2, b: 1 } }));
  });

  it("is the bare command without args", () => {
    expect(fixtureKey("list_repos", undefined)).toBe(fixtureKey("list_repos", {}));
  });
});

describe("encode / decode", () => {
  it("bytes round-trip", () => {
    const back = decode(encode(new Uint8Array([1, 2, 255]).buffer)) as ArrayBuffer;
    expect(Array.from(new Uint8Array(back))).toEqual([1, 2, 255]);
  });

  it("plain values pass through", () => {
    expect(decode(encode({ a: [1, "x", null] }))).toEqual({ a: [1, "x", null] });
  });
});
