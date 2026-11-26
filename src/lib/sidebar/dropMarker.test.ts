// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { hideMarker, indexAt, showMarker } from "./dropMarker";

function setup() {
  const node = document.createElement("div");
  node.getBoundingClientRect = () => ({ top: 0, bottom: 120, left: 0, right: 100, height: 120, width: 100 }) as DOMRect;
  const rows = [0, 1, 2].map((i) => {
    const row = document.createElement("div");
    row.getBoundingClientRect = () =>
      ({ top: i * 48, height: 40, bottom: i * 48 + 40, left: 0, right: 100, width: 100 }) as DOMRect;
    node.appendChild(row);
    return row;
  });
  document.body.appendChild(node);
  return { node, rows };
}

const marker = (node: HTMLElement) => node.querySelector<HTMLElement>(".drop-marker");

afterEach(() => (document.body.innerHTML = ""));

describe("dropMarker", () => {
  it("index_at_counts_midpoints", () => {
    const { rows } = setup();
    expect(indexAt(rows, 10)).toBe(0);
    expect(indexAt(rows, 50)).toBe(1);
    expect(indexAt(rows, 200)).toBe(3);
  });

  it("show_marker_centered_in_gap_before_kth", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    // gap 40..48, centre 44, 4px line
    expect(marker(node)!.style.top).toBe("42px");
  });

  it("show_marker_above_first", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 0);
    expect(marker(node)!.style.top).toBe("-6px");
  });

  it("show_marker_after_last", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 3);
    // last bottom 136 + 4
    expect(marker(node)!.style.top).toBe("138px");
  });

  it("show_marker_is_thick_and_rounded", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    expect(marker(node)!.style.height).toBe("4px");
    expect(marker(node)!.style.borderRadius).toBe("2px");
  });

  it("show_marker_reuses_element", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 0);
    showMarker(node, rows, 2);
    expect(node.querySelectorAll(".drop-marker").length).toBe(1);
  });

  it("hide_marker_removes", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    hideMarker(node);
    expect(marker(node)).toBeNull();
  });
});
