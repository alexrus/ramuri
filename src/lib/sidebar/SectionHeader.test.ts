// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import SectionHeader from "./SectionHeader.svelte";

const snip = (cls: string) => createRawSnippet(() => ({ render: () => `<span class="${cls}">x</span>` }));

afterEach(cleanup);

describe("SectionHeader", () => {
  it("shows title, count and an expanded chevron", () => {
    render(SectionHeader, { title: "Agents", count: 3, collapsed: false, onToggle: () => {} });
    expect(screen.getByText("Agents · 3")).toBeTruthy();
    const btn = screen.getByRole("button", { name: "Collapse Agents" });
    expect(btn.getAttribute("aria-expanded")).toBe("true");
  });

  it("toggles on chevron click", async () => {
    const onToggle = vi.fn();
    render(SectionHeader, { title: "Agents", count: 1, collapsed: true, onToggle });
    const btn = screen.getByRole("button", { name: "Expand Agents" });
    expect(btn.getAttribute("aria-expanded")).toBe("false");
    await fireEvent.click(btn);
    expect(onToggle).toHaveBeenCalledTimes(1);
  });

  it("renders the indicator only while collapsed", async () => {
    const { container, rerender } = render(SectionHeader, {
      title: "In progress",
      count: 2,
      collapsed: false,
      onToggle: () => {},
      indicator: snip("ind"),
    });
    expect(container.querySelector(".ind")).toBeNull();
    await rerender({ collapsed: true });
    expect(container.querySelector(".ind")).not.toBeNull();
  });

  it("renders the trailing snippet in both states", async () => {
    const { container, rerender } = render(SectionHeader, {
      title: "In progress",
      count: 2,
      collapsed: false,
      onToggle: () => {},
      trailing: snip("trail"),
    });
    expect(container.querySelector(".trail")).not.toBeNull();
    await rerender({ collapsed: true });
    expect(container.querySelector(".trail")).not.toBeNull();
  });
});
