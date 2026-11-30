import { describe, expect, it } from "vitest";
import {
  applyPreset,
  validateInterval,
  validateTimeout,
} from "@/components/usageScript/templates";
import { createUsageScript } from "@/types";

describe("usage script field validation (CCS-613)", () => {
  it.each([
    ["", 10, []],
    ["abc", 10, []],
    ["30", 30, []],
    ["2.7", 2, ["usageScript.timeoutMustBeInteger"]],
    ["-1", 10, ["usageScript.timeoutCannotBeNegative"]],
    [
      "-1.5",
      10,
      [
        "usageScript.timeoutMustBeInteger",
        "usageScript.timeoutCannotBeNegative",
      ],
    ],
  ])("timeout %j -> %d", (raw, value, keys) => {
    const result = validateTimeout(raw);
    expect(result.value).toBe(value);
    expect(result.notices.map((n) => n.key)).toEqual(keys);
  });

  it.each([
    ["", 0, []],
    ["15", 15, []],
    ["0", 0, []],
    ["2000", 1440, ["usageScript.intervalAdjusted"]],
    [
      "2.5",
      2,
      ["usageScript.intervalMustBeInteger", "usageScript.intervalAdjusted"],
    ],
    ["-4", 0, ["usageScript.intervalCannotBeNegative"]],
  ])("interval %j -> %d", (raw, value, keys) => {
    const result = validateInterval(raw);
    expect(result.value).toBe(value);
    expect(result.notices.map((n) => n.key)).toEqual(keys);
  });
});

describe("applyPreset (CCS-613)", () => {
  const base = createUsageScript({
    code: "old",
    apiKey: "k",
    baseUrl: "u",
    accessToken: "a",
    userId: "1",
  });

  it("clears every override for the custom template", () => {
    expect(applyPreset(base, "custom", "CUSTOM", undefined)).toMatchObject({
      code: "CUSTOM",
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    });
  });

  it("keeps key and URL for general, token and user for New API", () => {
    expect(applyPreset(base, "general", "G", undefined)).toMatchObject({
      apiKey: "k",
      baseUrl: "u",
      accessToken: undefined,
      userId: undefined,
    });
    expect(applyPreset(base, "newapi", "N", undefined)).toMatchObject({
      apiKey: undefined,
      baseUrl: "u",
      accessToken: "a",
      userId: "1",
    });
  });

  it("detects the coding plan provider and keeps only its credentials", () => {
    const next = applyPreset(
      { ...base, accessKeyId: "ak" },
      "token_plan",
      "",
      "https://api.kimi.com/coding/v1",
    );
    expect(next).toMatchObject({
      code: "",
      codingPlanProvider: "kimi",
      apiKey: undefined,
      accessKeyId: undefined,
    });
    const zen = applyPreset(
      { ...base, codingPlanProvider: "zenmux" },
      "token_plan",
      "",
      undefined,
    );
    expect(zen).toMatchObject({ apiKey: "k", baseUrl: "u" });
  });
});
