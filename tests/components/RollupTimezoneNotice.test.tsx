import { describe, expect, it } from "vitest";
import { formatUtcOffset } from "@/components/usage/RollupTimezoneNotice";

describe("formatUtcOffset (USE-22)", () => {
  it("formats signed hour/minute offsets", () => {
    expect(formatUtcOffset(480)).toBe("UTC+08:00");
    expect(formatUtcOffset(0)).toBe("UTC+00:00");
    expect(formatUtcOffset(-210)).toBe("UTC-03:30");
    expect(formatUtcOffset(345)).toBe("UTC+05:45");
  });
});
