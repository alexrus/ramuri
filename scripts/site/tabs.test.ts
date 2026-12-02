// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { beforeEach, describe, expect, it } from "vitest";

const SITE = resolve(__dirname, "../../site");
const KEYS = ["changes", "pull-requests", "terminals", "worktrees", "docker", "agents"];

beforeEach(() => {
  const html = readFileSync(join(SITE, "index.html"), "utf8");
  const parsed = new DOMParser().parseFromString(html, "text/html");
  document.body.innerHTML = parsed.body.innerHTML;
  const src = readFileSync(join(SITE, "tabs.js"), "utf8");
  new Function(src)();
});

const tab = (key: string) => document.getElementById(`tab-${key}`) as HTMLButtonElement;
const panel = (key: string) => document.getElementById(`panel-${key}`) as HTMLElement;

function expectSelected(key: string) {
  for (const k of KEYS) {
    const on = k === key;
    expect(tab(k).getAttribute("aria-selected"), k).toBe(on ? "true" : "false");
    expect(tab(k).getAttribute("tabindex"), k).toBe(on ? "0" : "-1");
    expect(panel(k).hidden, k).toBe(!on);
  }
}

function press(key: string, on: string) {
  tab(on).dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
}

describe("feature tabs", () => {
  it("click selects the tab and shows its panel", () => {
    tab("docker").click();
    expectSelected("docker");
  });

  it("ArrowRight moves to the next tab and focuses it", () => {
    press("ArrowRight", "changes");
    expectSelected("pull-requests");
    expect(document.activeElement).toBe(tab("pull-requests"));
  });

  it("ArrowLeft wraps from first to last", () => {
    press("ArrowLeft", "changes");
    expectSelected("agents");
    expect(document.activeElement).toBe(tab("agents"));
  });

  it("ArrowRight wraps from last to first", () => {
    tab("agents").click();
    press("ArrowRight", "agents");
    expectSelected("changes");
  });

  it("Home and End jump to the ends", () => {
    tab("terminals").click();
    press("End", "terminals");
    expectSelected("agents");
    press("Home", "agents");
    expectSelected("changes");
    expect(document.activeElement).toBe(tab("changes"));
  });
});
