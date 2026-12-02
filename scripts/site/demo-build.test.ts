import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const DEMO = resolve(__dirname, "../../site/demo");

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => (statSync(join(dir, f)).isDirectory() ? files(join(dir, f)) : [join(dir, f)]));
}

describe.skipIf(!existsSync(join(DEMO, "index.html")))("site/demo build", () => {
  const html = readFileSync(join(DEMO, "index.html"), "utf8");
  const all = files(DEMO);
  const js = all.filter((f) => f.endsWith(".js")).map((f) => readFileSync(f, "utf8")).join("\n");

  it("opens from disk: no module scripts", () => {
    expect(html).not.toMatch(/type="module"/);
    expect(html).toMatch(/<script defer src="\.\/assets\/[^"]+\.js"><\/script>/);
  });

  it("references only relative local files", () => {
    const refs = [...html.matchAll(/(?:src|href)="([^"]+)"/g)].map((m) => m[1]);
    expect(refs.filter((r) => !r.startsWith("./"))).toEqual([]);
    for (const r of refs) expect(existsSync(join(DEMO, r)), r).toBe(true);
  });

  it("loads nothing from other hosts", () => {
    const css = all.filter((f) => f.endsWith(".css")).map((f) => readFileSync(f, "utf8")).join("\n");
    expect(css).not.toMatch(/url\(\s*["']?(https?:)?\/\//);
    expect(html).not.toMatch(/(src|href)="(https?:)?\/\//);
  });

  it("carries the fixtures in the bundle", () => {
    expect(js).toContain("recordedAt");
  });

  it("stays under 8 MB", () => {
    const bytes = all.reduce((n, f) => n + statSync(f).size, 0);
    expect(bytes).toBeLessThan(8 * 1024 * 1024);
  });
});
