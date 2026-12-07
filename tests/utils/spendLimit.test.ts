import { describe, expect, it } from "vitest";
import type { ProviderLimitStatus } from "@/types/usage";
import {
  hasSpendLimits,
  isValidSpendLimit,
  parseSpendLimit,
  spendLimitsFromMeta,
  summarizeSpendLimit,
} from "@/utils/spendLimit";

const status = (
  overrides: Partial<ProviderLimitStatus> = {},
): ProviderLimitStatus => ({
  providerId: "p1",
  dailyUsage: "0.000000",
  dailyExceeded: false,
  monthlyUsage: "0.000000",
  monthlyExceeded: false,
  ...overrides,
});

describe("isValidSpendLimit / parseSpendLimit", () => {
  it("accepts positive decimals", () => {
    for (const value of ["5", "12.50", " 100 ", "0.01"]) {
      expect(isValidSpendLimit(value)).toBe(true);
    }
    expect(parseSpendLimit(" 12.50 ")).toBe(12.5);
  });

  it("rejects zero, negatives, non-numbers, NaN and inf", () => {
    for (const value of [
      "0",
      "0.0",
      "-1",
      "abc",
      "NaN",
      "inf",
      "Infinity",
      "",
    ]) {
      expect(isValidSpendLimit(value)).toBe(false);
      expect(parseSpendLimit(value)).toBeNull();
    }
    expect(parseSpendLimit(undefined)).toBeNull();
    expect(parseSpendLimit(5)).toBeNull();
  });
});

describe("hasSpendLimits / spendLimitsFromMeta", () => {
  it("detects whether any limit is set", () => {
    expect(hasSpendLimits(undefined)).toBe(false);
    expect(hasSpendLimits({})).toBe(false);
    expect(hasSpendLimits({ limitDailyUsd: "5" })).toBe(true);
    expect(hasSpendLimits({ limitMonthlyUsd: "100" })).toBe(true);
  });

  it("maps meta to form values", () => {
    expect(spendLimitsFromMeta(undefined)).toEqual({ daily: "", monthly: "" });
    expect(
      spendLimitsFromMeta({ limitDailyUsd: "5", limitMonthlyUsd: "100" }),
    ).toEqual({ daily: "5", monthly: "100" });
  });
});

describe("summarizeSpendLimit", () => {
  it("returns null when no limit is set", () => {
    expect(summarizeSpendLimit(status(), {})).toBeNull();
    expect(
      summarizeSpendLimit(status(), {
        limitDailyUsd: "0",
        limitMonthlyUsd: "abc",
      }),
    ).toBeNull();
  });

  it("picks the period with the highest ratio", () => {
    const summary = summarizeSpendLimit(
      status({ dailyUsage: "1.2", monthlyUsage: "10" }),
      { limitDailyUsd: "5", limitMonthlyUsd: "100" },
    );
    expect(summary).toMatchObject({
      period: "day",
      used: 1.2,
      limit: 5,
      limitText: "5",
      level: "ok",
    });
    expect(summary?.ratio).toBeCloseTo(0.24);

    const monthly = summarizeSpendLimit(
      status({ dailyUsage: "1", monthlyUsage: "60" }),
      { limitDailyUsd: "5", limitMonthlyUsd: "100" },
    );
    expect(monthly?.period).toBe("month");
  });

  it("warns at 80 % of the limit", () => {
    expect(
      summarizeSpendLimit(status({ dailyUsage: "3.99" }), {
        limitDailyUsd: "5",
      })?.level,
    ).toBe("ok");
    expect(
      summarizeSpendLimit(status({ dailyUsage: "4" }), { limitDailyUsd: "5" })
        ?.level,
    ).toBe("warn");
  });

  it("follows the backend's exceeded flags", () => {
    const summary = summarizeSpendLimit(
      status({
        dailyUsage: "5.000000",
        dailyExceeded: true,
        monthlyUsage: "5.000000",
      }),
      { limitDailyUsd: "5", limitMonthlyUsd: "6" },
    );
    expect(summary).toMatchObject({ period: "day", level: "exceeded" });

    // An exceeded period wins even if rounding left its ratio lower.
    const flagged = summarizeSpendLimit(
      status({
        dailyUsage: "4.999999",
        dailyExceeded: true,
        monthlyUsage: "5.9",
      }),
      { limitDailyUsd: "5", limitMonthlyUsd: "5.95" },
    );
    expect(flagged).toMatchObject({ period: "day", level: "exceeded" });
  });

  it("uses only the limits that are set", () => {
    const summary = summarizeSpendLimit(
      status({ dailyUsage: "100", monthlyUsage: "12" }),
      { limitMonthlyUsd: "100" },
    );
    expect(summary).toMatchObject({ period: "month", used: 12, limit: 100 });
  });
});
