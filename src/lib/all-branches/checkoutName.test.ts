import { describe, expect, it } from "vitest";
import { checkoutName } from "./checkoutName";

describe("checkoutName", () => {
  it("checkout_name_free", () => {
    expect(checkoutName(["main"], "origin", "dev")).toBe("dev");
  });
  it("checkout_name_taken_uses_remote_prefix", () => {
    expect(checkoutName(["main"], "upstream", "main")).toBe("upstream-main");
  });
  it("checkout_name_suffixes_2_then_3", () => {
    expect(checkoutName(["main", "upstream-main"], "upstream", "main")).toBe("upstream-main-2");
    expect(
      checkoutName(["main", "upstream-main", "upstream-main-2"], "upstream", "main"),
    ).toBe("upstream-main-3");
  });
});
