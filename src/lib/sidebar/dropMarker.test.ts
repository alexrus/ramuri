// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { hideMarker, indexAt, showMarker } from "./dropMarker";

/** Three 40px rows with 8px gaps (tops 0 / 48 / 96). Rects follow an inline translateY, like a browser. */
function setup() {
  const node = document.createElement("div");
  node.getBoundingClientRect = () => ({ top: 0, bottom: 136, left: 0, right: 100, height: 136, width: 100 }) as DOMRect;
  const rows = [0, 1, 2].map((i) => {
    const row = document.createElement("div");
    row.getBoundingClientRect = () => {
      const m = /translateY\((\d+)px\)/.exec(row.style.transform);
      const top = i * 48 + (m ? Number(m[1]) : 0);
      return { top, height: 40, bottom: top + 40, left: 0, right: 100, width: 100 } as DOMRect;
    };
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

  it("placeholder_takes_kth_row_slot", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    expect(marker(node)!.style.top).toBe("48px");
    expect(marker(node)!.style.height).toBe("16px");
  });

  it("placeholder_above_first", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 0);
    expect(marker(node)!.style.top).toBe("0px");
  });

  it("placeholder_after_last", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 3);
    // last bottom 136 + 8px gap
    expect(marker(node)!.style.top).toBe("144px");
  });

  it("rows_from_k_shift_down_to_make_room", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    expect(rows.map((r) => r.style.transform)).toEqual(["", "translateY(24px)", "translateY(24px)"]);
    expect(node.style.paddingBottom).toBe("24px");
  });

  it("moving_placeholder_unshifts_rows_above_it", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 0);
    showMarker(node, rows, 2);
    expect(rows.map((r) => r.style.transform)).toEqual(["", "", "translateY(24px)"]);
  });

  it("index_at_ignores_the_shift", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    // unshifted midpoints 20 / 68 / 116: y=80 is after row 1 even though row 1 is drawn at 72..112
    expect(indexAt(rows, 80)).toBe(2);
  });

  it("placeholder_is_a_dashed_blue_card", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    expect(marker(node)!.style.border).toContain("dashed");
    expect(marker(node)!.style.borderRadius).toBe("9px");
  });

  it("show_marker_reuses_element", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 0);
    showMarker(node, rows, 2);
    expect(node.querySelectorAll(".drop-marker").length).toBe(1);
  });

  it("hide_marker_restores_layout", () => {
    const { node, rows } = setup();
    showMarker(node, rows, 1);
    hideMarker(node);
    expect(marker(node)).toBeNull();
    expect(rows.map((r) => r.style.transform)).toEqual(["", "", ""]);
    expect(node.style.paddingBottom).toBe("");
  });
});
