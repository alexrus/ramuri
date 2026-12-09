// @vitest-environment jsdom
import { afterEach, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/svelte";
import FileIcon from "./FileIcon.svelte";
import { PATHS } from "../ui/icons";

afterEach(cleanup);

// the DOM serializes <path/> as <path></path>, so compare the last path's d
const inner = (c: HTMLElement) => [...c.querySelectorAll("svg.fi path")].at(-1)!.getAttribute("d");
const d = (name: keyof typeof PATHS) => [...PATHS[name].matchAll(/ d="([^"]+)"/g)].at(-1)![1];

it("renders the Lucide icon for the file", () => {
  expect(inner(render(FileIcon, { name: "a.ts" }).container)).toBe(d("file-code"));
});

it("renders the open folder icon", () => {
  expect(inner(render(FileIcon, { name: "src", dir: true, open: true }).container)).toBe(d("folder-open"));
});
