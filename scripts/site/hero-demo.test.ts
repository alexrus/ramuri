// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

const SCRIPT = readFileSync(resolve(__dirname, "../../site/hero-demo.js"), "utf8");
type W = Record<string, unknown>;
let resize: (() => void) | null = null;

function setup(width: number, column: number): void {
  document.body.innerHTML = `
    <figure class="hero-shot">
      <picture><img src="images/worktrees.png" alt="x"></picture>
      <div class="live-frame" hidden><iframe data-src="demo/index.html" title="Ramuri live demo" width="1440" height="900"></iframe></div>
    </figure>`;
  Object.defineProperty(window, "innerWidth", { value: width, configurable: true });
  const fig = document.querySelector(".hero-shot") as HTMLElement;
  Object.defineProperty(fig, "clientWidth", { value: column, configurable: true });
  (window as unknown as W).ResizeObserver = class {
    constructor(cb: () => void) {
      resize = cb;
    }
    observe() {}
  };
  new Function(SCRIPT)();
}

afterEach(() => {
  document.body.innerHTML = "";
  resize = null;
});

describe("hero-demo.js", () => {
  it("wide screens show the frame scaled to the column", () => {
    setup(1280, 720);
    const frame = document.querySelector(".live-frame") as HTMLElement;
    const iframe = frame.querySelector("iframe")!;
    expect(frame.hidden).toBe(false);
    expect(iframe.getAttribute("src")).toBe("demo/index.html");
    expect(iframe.style.transform).toBe("scale(0.5)");
    expect(frame.style.height).toBe("450px");
    Object.defineProperty(document.querySelector(".hero-shot"), "clientWidth", { value: 1440 });
    resize!();
    expect(iframe.style.transform).toBe("scale(1)");
  });

  it("narrow screens keep the screenshot", () => {
    setup(600, 568);
    expect((document.querySelector(".live-frame") as HTMLElement).hidden).toBe(true);
    expect(document.querySelector("iframe")!.hasAttribute("src")).toBe(false);
  });

  it("picture hides only after the iframe loads", () => {
    setup(1280, 720);
    const pic = document.querySelector("picture") as HTMLElement;
    expect(pic.hidden).toBe(false);
    document.querySelector("iframe")!.dispatchEvent(new Event("load"));
    expect(pic.hidden).toBe(true);
  });
});
