// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import Icon from "./Icon.svelte";
import { PATHS, type IconName } from "./icons";

afterEach(() => cleanup());

describe("Icon", () => {
  it("renders_each_icon", () => {
    const names = Object.keys(PATHS) as IconName[];
    expect(names.length).toBe(20);
    for (const name of names) {
      const { container, unmount } = render(Icon, { props: { name } });
      const svg = container.querySelector("svg");
      expect(svg).not.toBeNull();
      expect(svg!.getAttribute("aria-hidden")).toBe("true");
      expect(svg!.children.length).toBeGreaterThan(0);
      unmount();
    }
  });
});
