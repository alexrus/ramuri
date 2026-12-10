import { describe, expect, it } from "vitest";
import { avatarColor, initials } from "./avatar";
import { laneColor } from "../tree/logic";

describe("avatar", () => {
  it("initials_of_first_two_words", () => {
    expect(initials("Alex Rus")).toBe("AR");
    expect(initials("ana maria pop")).toBe("AM");
    expect(initials("  ")).toBe("?");
  });

  it("color_is_stable_lane_color", () => {
    expect(avatarColor("Alex Rus")).toBe(avatarColor("Alex Rus"));
    let h = 0;
    for (const ch of "Ab") h = (h * 31 + ch.charCodeAt(0)) >>> 0;
    expect(avatarColor("Ab")).toBe(laneColor(h));
  });
});
