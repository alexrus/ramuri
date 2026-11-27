import { describe, expect, it } from "vitest";
import { composeFileRel } from "./composeFile";

describe("composeFileRel", () => {
  it("relative_inside_root", () => {
    expect(composeFileRel("/r", "/r/a/compose.yml")).toBe("a/compose.yml");
    expect(composeFileRel("/r/", "/r/compose.yml")).toBe("compose.yml");
  });
  it("null_outside_root_or_with_dotdot", () => {
    expect(composeFileRel("/r", "/other/compose.yml")).toBeNull();
    expect(composeFileRel("/r", "/rx/compose.yml")).toBeNull();
    expect(composeFileRel("/r", "/r/../x/compose.yml")).toBeNull();
  });
});
