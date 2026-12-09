// @vitest-environment jsdom
import { afterEach, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import FileIcon from "./FileIcon.svelte";
import { fileIcon, folderIcon } from "./icons";

afterEach(cleanup);

it("renders the file icon", () => {
  const r = render(FileIcon, { name: "a.ts" });
  const img = r.container.querySelector("img.fi-dark")!;
  expect(img.getAttribute("src")).toBe(fileIcon("a.ts").dark);
  expect(img.getAttribute("alt")).toBe("");
});

it("renders the open folder icon", () => {
  const r = render(FileIcon, { name: "src", dir: true, open: true });
  expect(r.container.querySelector("img.fi-dark")!.getAttribute("src")).toBe(folderIcon("src", true).dark);
});

it("adds a light image only when a light variant exists", () => {
  expect(render(FileIcon, { name: "a.ts" }).container.querySelector("img.fi-light")).toBeNull();
  const light = render(FileIcon, { name: "a.toml" }).container.querySelector("img.fi-light")!;
  expect(light.getAttribute("src")).toBe(fileIcon("a.toml").light);
});
