// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import type { FileDiff } from "../generated/FileDiff";
import type { DiffLine } from "../generated/DiffLine";
import DiffViewer from "./DiffViewer.svelte";
import { resetLineWrapOverride, toggleLineWrap } from "../stores/lineWrap.svelte";

function mk(lines: DiffLine[], over: Partial<FileDiff> = {}): FileDiff {
  return {
    oldPath: "a.ts",
    newPath: "a.ts",
    status: "M",
    binary: false,
    binarySize: null,
    submodule: null,
    modeChange: null,
    hunks: [{ header: "@@ -1 +1 @@", lines }],
    lineCount: lines.length,
    tooLarge: false,
    ...over,
  };
}
const line = (n: number, text = `line ${n}`, over: Partial<DiffLine> = {}): DiffLine => ({
  kind: "add",
  oldNo: null,
  newNo: n,
  text,
  truncated: false,
  ...over,
});

beforeEach(() => {
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(600);
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  resetLineWrapOverride();
});

describe("DiffViewer line wrap", () => {
  it("wraps when lineWrap is on", async () => {
    const { container } = render(DiffViewer, { diff: mk([line(1)]), loading: false, onShowFull: () => {} });
    await tick();
    // no saved settings in tests: the default (on) applies
    expect(container.querySelector(".diff")!.classList.contains("wrap")).toBe(true);
    toggleLineWrap();
    await tick();
    expect(container.querySelector(".diff")!.classList.contains("wrap")).toBe(false);
  });
});

const fakeHl = {
  codeToTokensBase: (code: string) =>
    code.split("\n").map((l) => [{ content: l, color: "#ff0000", offset: 0 }]),
  getLoadedLanguages: () => ["typescript"],
};

describe("DiffViewer", () => {
  it("renders_only_visible_rows", async () => {
    const lines = Array.from({ length: 10_000 }, (_, i) => line(i + 1));
    const { container } = render(DiffViewer, {
      diff: mk(lines, { newPath: "a.xyz", oldPath: "a.xyz" }),
      loading: false,
      onShowFull: () => {},
    });
    await tick();
    const n = container.querySelectorAll("[data-row]").length;
    expect(n).toBeGreaterThan(0);
    expect(n).toBeLessThan(200);
  });

  it("large_diff_show_calls_on_show_full", async () => {
    const onShowFull = vi.fn();
    render(DiffViewer, {
      diff: mk([], { tooLarge: true, lineCount: 6000 }),
      loading: false,
      onShowFull,
    });
    expect(screen.getByText(/Large diff \(6000 lines\)/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Show diff" }));
    expect(onShowFull).toHaveBeenCalledOnce();
  });

  it("large_unread_file_shows_size", () => {
    render(DiffViewer, {
      diff: mk([], { tooLarge: true, lineCount: 0, binarySize: 9 * 1024 * 1024 }),
      loading: false,
      onShowFull: () => {},
    });
    expect(screen.getByText("Large diff (9.0 MB)")).toBeTruthy();
  });

  it("plain_until_highlighter_ready", async () => {
    let resolve!: (h: any) => void;
    const highlighter = vi.fn(() => new Promise<any>((r) => (resolve = r)));
    const { container } = render(DiffViewer, {
      diff: mk([line(1, "const x = 1")]),
      loading: false,
      onShowFull: () => {},
      highlighter,
    });
    await tick();
    expect(container.textContent).toContain("const x = 1");
    expect(container.querySelectorAll("[data-tok]").length).toBe(0);
    resolve(fakeHl);
    await vi.waitFor(() => expect(container.querySelectorAll("[data-tok]").length).toBe(1));
    const tok = container.querySelector("[data-tok]") as HTMLElement;
    expect(tok.textContent).toBe("const x = 1");
    expect(tok.style.color).toBe("rgb(255, 0, 0)");
  });

  it("unknown_language_stays_plain", async () => {
    const highlighter = vi.fn(async () => fakeHl as any);
    const { container } = render(DiffViewer, {
      diff: mk([line(1, "hello")], { oldPath: "file.xyz", newPath: "file.xyz" }),
      loading: false,
      onShowFull: () => {},
      highlighter,
    });
    await tick();
    await tick();
    expect(highlighter).not.toHaveBeenCalled();
    expect(container.querySelectorAll("[data-tok]").length).toBe(0);
  });

  it("truncated_line_shows_ellipsis", async () => {
    const { container } = render(DiffViewer, {
      diff: mk([line(1, "abc", { truncated: true })], { oldPath: "f.xyz", newPath: "f.xyz" }),
      loading: false,
      onShowFull: () => {},
    });
    await tick();
    expect(container.querySelector("[data-row] .code")?.textContent).toBe("abc…");
  });

  it("skeleton_while_loading_without_diff_and_keeps_old_diff", async () => {
    const { container, rerender } = render(DiffViewer, { diff: null, loading: true, onShowFull: () => {} });
    expect(container.querySelector("[data-skeleton]")).toBeTruthy();
    await rerender({ diff: mk([line(1, "kept")], { oldPath: "f.xyz", newPath: "f.xyz" }), loading: false });
    await rerender({ loading: true });
    expect(container.querySelector("[data-skeleton]")).toBeNull();
    expect(container.textContent).toContain("kept");
  });

  it("special state text", () => {
    render(DiffViewer, {
      diff: mk([], { binary: true, binarySize: 1500, hunks: [] }),
      loading: false,
      onShowFull: () => {},
    });
    expect(screen.getByText("Binary file, 2 KB")).toBeTruthy();
  });

  it("scroll_resets_on_new_file_but_kept_on_refresh", async () => {
    const lines = Array.from({ length: 1000 }, (_, i) => line(i + 1));
    const a = mk(lines, { oldPath: "a.xyz", newPath: "a.xyz" });
    const { container, rerender } = render(DiffViewer, { diff: a, loading: false, onShowFull: () => {} });
    await tick();
    const first = () => Number(container.querySelector("[data-row]")?.getAttribute("data-row"));
    const scroller = () => container.querySelector(".scroller") as HTMLElement;
    scroller().scrollTop = 4000;
    await fireEvent.scroll(scroller());
    expect(first()).toBe(200 - 20);
    await rerender({ diff: mk(lines, { oldPath: "a.xyz", newPath: "a.xyz" }) });
    await tick();
    expect(first()).toBe(200 - 20);
    await rerender({ diff: mk(lines, { oldPath: "b.xyz", newPath: "b.xyz" }) });
    await tick();
    expect(first()).toBe(0);
  });
});
