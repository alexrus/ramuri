import { describe, expect, it } from "vitest";
import { worstChecks } from "./checks";

describe("worstChecks", () => {
  it("orders failed > running > passed > none", () => {
    expect(worstChecks([])).toBe("none");
    expect(worstChecks(["passed", "none"])).toBe("passed");
    expect(worstChecks(["passed", "running", "none"])).toBe("running");
    expect(worstChecks(["running", "failed", "passed"])).toBe("failed");
  });
});
