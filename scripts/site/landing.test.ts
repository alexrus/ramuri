// @vitest-environment jsdom
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";

const SITE = resolve(__dirname, "../../site");
const TAB_KEYS = ["changes", "pull-requests", "terminals", "worktrees", "docker", "agents"];

let doc: Document;
let css: string;

beforeAll(() => {
  const html = readFileSync(join(SITE, "index.html"), "utf8");
  doc = new DOMParser().parseFromString(html, "text/html");
  css = readFileSync(join(SITE, "style.css"), "utf8");
});

/** Every URL in a srcset attribute ("a.png 1x, b.png 2x" → ["a.png", "b.png"]). */
function srcsetUrls(srcset: string): string[] {
  return srcset
    .split(",")
    .map((part) => part.trim().split(/\s+/)[0])
    .filter(Boolean);
}

/** First `--name: #rrggbb;` of each custom property in a CSS chunk. */
function tokens(chunk: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of chunk.matchAll(/(--[\w-]+):\s*(#[0-9a-fA-F]{6})\s*;/g)) out[m[1]] ??= m[2];
  return out;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function resourceUrls(): string[] {
  const urls: string[] = [];
  doc.querySelectorAll("img[src]").forEach((el) => urls.push(el.getAttribute("src")!));
  doc.querySelectorAll("source[srcset]").forEach((el) => urls.push(...srcsetUrls(el.getAttribute("srcset")!)));
  doc.querySelectorAll("script[src]").forEach((el) => urls.push(el.getAttribute("src")!));
  doc.querySelectorAll("link[href]").forEach((el) => urls.push(el.getAttribute("href")!));
  return urls;
}

describe("landing page", () => {
  it("every local image exists", () => {
    const images: string[] = [];
    doc.querySelectorAll("img[src]").forEach((el) => images.push(el.getAttribute("src")!));
    doc.querySelectorAll("source[srcset]").forEach((el) => images.push(...srcsetUrls(el.getAttribute("srcset")!)));
    expect(images.length).toBeGreaterThan(0);
    const missing = images.filter((src) => !existsSync(join(SITE, src)));
    expect(missing).toEqual([]);
  });

  it("uses only relative local paths", () => {
    const absolute = resourceUrls().filter((url) => url.startsWith("/"));
    expect(absolute).toEqual([]);
  });

  it("loads nothing from other hosts", () => {
    const external = resourceUrls().filter((url) => /^(https?:)?\/\//.test(url));
    expect(external).toEqual([]);
    expect(css).not.toMatch(/@import/);
    expect(css).not.toMatch(/url\(\s*["']?(https?:)?\/\//);
  });

  it("every in-page anchor resolves", () => {
    const broken: string[] = [];
    doc.querySelectorAll('a[href^="#"]').forEach((a) => {
      const id = a.getAttribute("href")!.slice(1);
      if (id && !doc.getElementById(id)) broken.push(id);
    });
    expect(broken).toEqual([]);
  });

  it("has the agreed sections", () => {
    for (const id of ["features", "settings", "get-started"]) expect(doc.getElementById(id), id).not.toBeNull();
    expect(doc.querySelector("h1")?.textContent?.trim()).toBe("Your repos, at a glance.");
    expect(doc.querySelector('a[href="https://github.com/alexrus/ramuri"]')).not.toBeNull();
  });

  it("shows the first panel without tabs.js", () => {
    const tabs = Array.from(doc.querySelectorAll('[role="tab"]'));
    expect(tabs.map((t) => t.id)).toEqual(TAB_KEYS.map((k) => `tab-${k}`));
    tabs.forEach((t, i) => {
      expect(t.getAttribute("aria-controls")).toBe(`panel-${TAB_KEYS[i]}`);
      expect(t.getAttribute("aria-selected")).toBe(i === 0 ? "true" : "false");
      expect(t.getAttribute("tabindex")).toBe(i === 0 ? "0" : "-1");
    });
    TAB_KEYS.forEach((k, i) => {
      const panel = doc.getElementById(`panel-${k}`);
      expect(panel?.getAttribute("role")).toBe("tabpanel");
      expect(panel?.getAttribute("aria-labelledby")).toBe(`tab-${k}`);
      expect(panel?.hasAttribute("hidden")).toBe(i !== 0);
    });
  });

  it("every screenshot has a dark variant", () => {
    const missing: string[] = [];
    doc.querySelectorAll("img[src]").forEach((img) => {
      const src = img.getAttribute("src")!;
      const dark = src.replace(/\.png$/, "-dark.png");
      const source = img.parentElement?.tagName === "PICTURE"
        ? img.parentElement.querySelector('source[media="(prefers-color-scheme: dark)"]')
        : null;
      if (source?.getAttribute("srcset") !== dark) missing.push(src);
    });
    expect(missing).toEqual([]);
  });

  it("every copied image is used", () => {
    const used = new Set<string>();
    doc.querySelectorAll("img[src]").forEach((el) => used.add(el.getAttribute("src")!));
    doc.querySelectorAll("source[srcset]").forEach((el) => srcsetUrls(el.getAttribute("srcset")!).forEach((u) => used.add(u)));
    const orphans = readdirSync(join(SITE, "images"))
      .map((f) => `images/${f}`)
      .filter((f) => !used.has(f));
    expect(orphans).toEqual([]);
  });

  it("links and labels meet WCAG AA contrast in both themes", () => {
    const light = tokens(css.split("@media (prefers-color-scheme: dark)")[0]);
    const dark = tokens(css.split("@media (prefers-color-scheme: dark)")[1]);
    for (const [name, t] of [["light", light], ["dark", dark]] as const) {
      expect(contrast(t["--accent"], t["--bg"]), `${name} accent`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(t["--muted"], t["--bg"]), `${name} muted`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("Docker copy only claims search on container logs", () => {
    const text = doc.getElementById("features")?.textContent?.replace(/\s+/g, " ") ?? "";
    expect(text).not.toContain("combined or per-container logs with search");
  });

  it("settings section covers every settings group", () => {
    const text = doc.getElementById("settings")?.textContent ?? "";
    for (const group of ["General", "File groups", "Fetch & pull", "GitHub", "Tools", "Docker", "Agents"]) {
      expect(text, group).toContain(group);
    }
  });
});
