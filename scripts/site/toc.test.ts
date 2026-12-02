// @vitest-environment jsdom
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

const SCRIPT = readFileSync(resolve(__dirname, "../../site/toc.js"), "utf8");

type Callback = (entries: { isIntersecting: boolean; target: Element }[]) => void;

function setup(): void {
  document.body.innerHTML = `
    <nav class="toc"><ol>
      <li><a href="#f-one">One</a></li>
      <li><a href="#f-two">Two</a></li>
    </ol></nav>
    <article id="f-one"></article>
    <article id="f-two"></article>`;
}

function run(): void {
  new Function(SCRIPT)();
}

afterEach(() => {
  delete (window as unknown as Record<string, unknown>).IntersectionObserver;
  document.body.innerHTML = "";
});

describe("toc.js", () => {
  it("marks the link of the section on screen with aria-current=location", () => {
    setup();
    let callback: Callback = () => {};
    const observed: Element[] = [];
    (window as unknown as Record<string, unknown>).IntersectionObserver = class {
      constructor(cb: Callback) { callback = cb; }
      observe(el: Element) { observed.push(el); }
    };
    run();
    expect(observed.map((e) => e.id)).toEqual(["f-one", "f-two"]);

    callback([{ isIntersecting: true, target: document.getElementById("f-two")! }]);
    const [one, two] = Array.from(document.querySelectorAll(".toc a"));
    expect(two.getAttribute("aria-current")).toBe("location");
    expect(one.hasAttribute("aria-current")).toBe(false);

    callback([{ isIntersecting: true, target: document.getElementById("f-one")! }]);
    expect(one.getAttribute("aria-current")).toBe("location");
    expect(two.hasAttribute("aria-current")).toBe(false);
  });

  it("does nothing without IntersectionObserver", () => {
    setup();
    expect(run).not.toThrow();
    expect(document.querySelectorAll("[aria-current]").length).toBe(0);
  });
});
