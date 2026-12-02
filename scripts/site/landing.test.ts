// @vitest-environment jsdom
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const SITE = resolve(__dirname, "../../site");

/** The site's pages with their stylesheet. */
const PAGES = [{ file: "index.html", css: "style.css" }];

/** Focused crops, one per feature (see scripts/site/crops.json). */
const CROPS = JSON.parse(readFileSync(resolve(__dirname, "crops.json"), "utf8")) as Record<string, unknown>;

function load(file: string): Document {
  return new DOMParser().parseFromString(readFileSync(join(SITE, file), "utf8"), "text/html");
}

/** Every URL in a srcset attribute ("a.png 1x, b.png 2x" → ["a.png", "b.png"]). */
function srcsetUrls(srcset: string): string[] {
  return srcset
    .split(",")
    .map((part) => part.trim().split(/\s+/)[0])
    .filter(Boolean);
}

function imageUrls(doc: Document): string[] {
  const urls: string[] = [];
  doc.querySelectorAll("img[src]").forEach((el) => urls.push(el.getAttribute("src")!));
  doc.querySelectorAll("source[srcset]").forEach((el) => urls.push(...srcsetUrls(el.getAttribute("srcset")!)));
  doc.querySelectorAll('meta[property="og:image"]').forEach((el) => urls.push(el.getAttribute("content")!));
  return urls;
}

function resourceUrls(doc: Document): string[] {
  const urls = imageUrls(doc);
  doc.querySelectorAll("script[src]").forEach((el) => urls.push(el.getAttribute("src")!));
  doc.querySelectorAll("link[href]").forEach((el) => urls.push(el.getAttribute("href")!));
  return urls;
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

function filesUnder(dir: string, prefix: string): string[] {
  return readdirSync(dir).flatMap((f) =>
    statSync(join(dir, f)).isDirectory() ? filesUnder(join(dir, f), `${prefix}${f}/`) : [`${prefix}${f}`],
  );
}

describe.each(PAGES)("$file", ({ file, css: cssFile }) => {
  const doc = load(file);
  const css = readFileSync(join(SITE, cssFile), "utf8");

  it("links its own stylesheet", () => {
    expect(doc.querySelector(`link[rel="stylesheet"][href="${cssFile}"]`)).not.toBeNull();
  });

  it("every local image exists", () => {
    const missing = imageUrls(doc).filter((src) => !existsSync(join(SITE, src)));
    expect(missing).toEqual([]);
  });

  it("uses only relative local paths", () => {
    expect(resourceUrls(doc).filter((url) => url.startsWith("/"))).toEqual([]);
  });

  it("loads nothing from other hosts", () => {
    expect(resourceUrls(doc).filter((url) => /^(https?:)?\/\//.test(url))).toEqual([]);
    expect(css).not.toMatch(/@import/);
    expect(css).not.toMatch(/url\(\s*["']?(https?:)?\/\//);
  });

  it("every local script and stylesheet exists", () => {
    const local = resourceUrls(doc).filter((u) => !/^(https?:)?\/\//.test(u));
    expect(local.filter((u) => !existsSync(join(SITE, u)))).toEqual([]);
  });

  it("every in-page anchor resolves", () => {
    const broken: string[] = [];
    doc.querySelectorAll('a[href^="#"]').forEach((a) => {
      const id = a.getAttribute("href")!.slice(1);
      if (id && !doc.getElementById(id)) broken.push(id);
    });
    expect(broken).toEqual([]);
  });

  it("every screenshot has a dark variant", () => {
    const missing: string[] = [];
    doc.querySelectorAll('img[src$=".png"]').forEach((img) => {
      const src = img.getAttribute("src")!;
      const dark = src.replace(/\.png$/, "-dark.png");
      const source = img.parentElement?.tagName === "PICTURE"
        ? img.parentElement.querySelector('source[media="(prefers-color-scheme: dark)"]')
        : null;
      if (source?.getAttribute("srcset") !== dark) missing.push(src);
    });
    expect(missing).toEqual([]);
  });

  it("links and labels meet WCAG AA contrast in both themes", () => {
    const [lightCss, darkCss] = css.split("@media (prefers-color-scheme: dark)");
    expect(darkCss, "dark theme block").toBeDefined();
    const light = tokens(lightCss);
    const dark = tokens(darkCss);
    for (const [name, t] of [["light", light], ["dark", dark]] as const) {
      expect(contrast(t["--accent"], t["--bg"]), `${name} accent`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(t["--muted"], t["--bg"]), `${name} muted`).toBeGreaterThanOrEqual(4.5);
      expect(contrast(t["--text"], t["--bg"]), `${name} text`).toBeGreaterThanOrEqual(7);
    }
  });

  it("has the GitHub link, the sections and every settings group", () => {
    expect(doc.querySelector('a[href="https://github.com/alexrus/ramuri"]')).not.toBeNull();
    for (const id of ["features", "settings", "get-started"]) expect(doc.getElementById(id), id).not.toBeNull();
    const text = doc.getElementById("settings")?.textContent ?? "";
    for (const group of ["General", "File groups", "Fetch & pull", "GitHub", "Tools", "Docker", "Agents"]) {
      expect(text, group).toContain(group);
    }
  });

  it("Docker copy only claims search on container logs", () => {
    const text = doc.getElementById("features")?.textContent?.replace(/\s+/g, " ") ?? "";
    expect(text).not.toContain("combined or per-container logs with search");
  });

  it("uses every focused crop in the feature sections", () => {
    const shots = Array.from(doc.querySelectorAll("#features img")).map((i) => i.getAttribute("src"));
    for (const name of Object.keys(CROPS).filter((k) => !k.startsWith("_"))) {
      expect(shots, name).toContain(`images/crops/${name}.png`);
    }
  });

  it("every image has alt text and its real size", () => {
    const bad: string[] = [];
    doc.querySelectorAll('img[src$=".png"]').forEach((img) => {
      const src = img.getAttribute("src")!;
      const png = readFileSync(join(SITE, src));
      const [w, h] = [png.readUInt32BE(16), png.readUInt32BE(20)];
      if (!img.getAttribute("alt")?.trim()) bad.push(`${src}: no alt`);
      if (img.getAttribute("width") !== String(w) || img.getAttribute("height") !== String(h)) {
        bad.push(`${src}: ${img.getAttribute("width")}x${img.getAttribute("height")} != ${w}x${h}`);
      }
    });
    expect(bad).toEqual([]);
  });

  it("explains what keeps a repo active", () => {
    const text = doc.getElementById("f-repos")?.textContent?.replace(/\s+/g, " ") ?? "";
    for (const rule of ["activity window", "terminals is running", "containers is running", "working or waiting", "by hand", "teammates do not"]) {
      expect(text, rule).toContain(rule);
    }
  });

  it("describes the agent states, cache timer and notifications", () => {
    const text = doc.getElementById("f-agents")?.textContent?.replace(/\s+/g, " ") ?? "";
    for (const fact of ["orange", "Dock", "Show terminal", "Open in Claude", "cache", "notification", "Review changes"]) {
      expect(text, fact).toContain(fact);
    }
  });

  it("says Docker projects are found automatically", () => {
    const text = doc.getElementById("f-docker")?.textContent?.replace(/\s+/g, " ") ?? "";
    expect(text).toContain("nothing to configure");
    expect(text).toContain("keeps its repo active");
  });

  it("hero embeds the live demo", () => {
    const frame = doc.querySelector(".hero-shot .live-frame iframe");
    // data-src: hero-demo.js loads it only on wide screens, so phones skip the download.
    expect(frame?.getAttribute("data-src")).toBe("demo/index.html");
    expect(frame?.hasAttribute("src")).toBe(false);
    expect(frame?.getAttribute("title")?.trim()).toBeTruthy();
    expect(existsSync(join(SITE, "demo/index.html"))).toBe(true);
    expect(doc.querySelector('script[src="hero-demo.js"][defer]')).not.toBeNull();
  });

  it("hero keeps the screenshot fallback with its dark source", () => {
    const pic = doc.querySelector(".hero-shot picture");
    expect(pic?.querySelector("img")?.getAttribute("src")).toBe("images/worktrees.png");
    expect(pic?.querySelector('source[media="(prefers-color-scheme: dark)"]')?.getAttribute("srcset")).toBe(
      "images/worktrees-dark.png",
    );
  });

  it("caption links to the full-screen demo", () => {
    const cap = doc.querySelector(".hero-shot figcaption");
    expect(cap?.textContent).toContain("Live demo");
    expect(cap?.querySelector('a[href="demo/index.html"]')?.textContent).toBe("Open the live demo");
  });

  it("uses the app icon as favicon and next to the name", () => {
    expect(doc.querySelector('link[rel="icon"][type="image/svg+xml"]')?.getAttribute("href")).toBe("images/icon.svg");
    for (const where of [".bar .brand", ".footer .brand"]) {
      const img = doc.querySelector(`${where} img`);
      expect(img?.getAttribute("src"), where).toBe("images/icon.svg");
      // Decorative: the name next to it already says "Ramuri".
      expect(img?.getAttribute("alt"), where).toBe("");
    }
    expect(readFileSync(join(SITE, "images/icon.svg"), "utf8")).toContain("#ff5a45");
  });

  it("ends with a call to action carrying the app icon", () => {
    const cta = doc.querySelector("main section.cta");
    expect(cta?.querySelector('img[src="images/icon.svg"]')?.getAttribute("alt")).toBe("Ramuri app icon");
    expect(cta?.querySelector("h2")?.textContent).toBe("Ramuri for macOS");
    expect(cta?.querySelector('a[href="https://github.com/alexrus/ramuri"]')).not.toBeNull();
  });

  it("takes its accent from the app icon", () => {
    const light = tokens(css.split("@media (prefers-color-scheme: dark)")[0]);
    expect(light["--leaf"]).toBe("#ff5a45");
    expect(light["--ink"]).toBe("#22195a");
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(light["--accent"].slice(i, i + 2), 16));
    expect(r, "accent is the icon's coral").toBeGreaterThan(g + b);
  });

  it("button text is readable on the accent in both themes", () => {
    for (const chunk of css.split("@media (prefers-color-scheme: dark)")) {
      const t = tokens(chunk);
      if (t["--btn-text"]) expect(contrast(t["--btn-text"], t["--accent"])).toBeGreaterThanOrEqual(4.5);
    }
  });

  it("has a social preview card", () => {
    const meta = (p: string) => doc.querySelector(`meta[property="${p}"], meta[name="${p}"]`)?.getAttribute("content");
    expect(meta("og:title")).toContain("Ramuri");
    expect(meta("og:description")).toBeTruthy();
    expect(meta("og:image")).toBe("images/og.png");
    expect(meta("twitter:card")).toBe("summary_large_image");
    const png = readFileSync(join(SITE, "images/og.png"));
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([1200, 630]);
  });

  it("the feature list is a navigation landmark", () => {
    expect(doc.querySelector('nav.toc[aria-label="Features"]')).not.toBeNull();
  });
});

describe("site", () => {
  it("every copied image is used by some page", () => {
    const used = new Set(PAGES.flatMap((p) => imageUrls(load(p.file))));
    const orphans = filesUnder(join(SITE, "images"), "images/").filter((f) => !used.has(f));
    expect(orphans).toEqual([]);
  });
});
