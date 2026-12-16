// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import { parseMarkdown } from "./markdown";
import Markdown from "./Markdown.svelte";

afterEach(cleanup);

const p = (text: string) => ({ kind: "p", inline: [{ text }] });
describe("parseMarkdown", () => {
  it.each([
    ["one\ntwo\n\nthree", [p("one\ntwo"), p("three")]],
    ["## Done", [{ kind: "h", inline: [{ text: "Done" }] }]],
    ["- a\n* b", [{ kind: "ul", start: 1, items: [[{ text: "a" }], [{ text: "b" }]] }]],
    ["3. a\n4. b", [{ kind: "ol", start: 3, items: [[{ text: "a" }], [{ text: "b" }]] }]],
    ["- a\n  more\n  - b", [{ kind: "ul", start: 1, items: [[{ text: "a\nmore" }], [{ text: "b" }]] }]],
    [
      "run `x` **now**",
      [{ kind: "p", inline: [{ text: "run " }, { text: "x", code: true }, { text: " " }, { text: "now", bold: true }] }],
    ],
    ["**`x`**", [{ kind: "p", inline: [{ text: "x", bold: true, code: true }] }]],
    ["```ts\na **b**\n```", [{ kind: "code", text: "a **b**" }]],
    ["```\nnever closed", [{ kind: "code", text: "never closed" }]],
    ["[a](http://b)", [p("[a](http://b)")]],
    ["2 ** 3 and a_b", [p("2 ** 3 and a_b")]],
    ["", []],
  ])("parses %j", (src, want) => expect(parseMarkdown(src)).toEqual(want));
});

describe("Markdown", () => {
  it("shows HTML as text", () => {
    const { container } = render(Markdown, { text: "<img src=x onerror=alert(1)>" });
    expect(container.textContent).toContain("<img src=x onerror=alert(1)>");
    expect(container.querySelector("img")).toBeNull();
  });
  it("renders bold, code and lists as elements", () => {
    const { container } = render(Markdown, { text: "**All** `x`\n\n- a\n- b" });
    expect(container.querySelector("strong")?.textContent).toBe("All");
    expect(container.querySelector("code")?.textContent).toBe("x");
    expect(container.querySelectorAll("li")).toHaveLength(2);
  });
});
