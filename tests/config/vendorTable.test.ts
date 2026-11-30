import fs from "node:fs";
import { describe, expect, it } from "vitest";
import { VENDORS } from "@/config/vendors";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";

const PRESET_FILES = [
  "claudeProviderPresets",
  "claudeDesktopProviderPresets",
  "codexProviderPresets",
  "geminiProviderPresets",
  "hermesProviderPresets",
  "openclawProviderPresets",
  "opencodeProviderPresets",
  "universalProviderPresets",
];
const read = (f: string) => fs.readFileSync(`src/config/${f}.ts`, "utf8");
const lines = (f: string) => read(f).split("\n").length - 1;

describe("REF-13 vendor table", () => {
  it("sponsor flags live only in vendors.ts", () => {
    for (const f of PRESET_FILES) {
      expect(read(f)).not.toMatch(
        /\b(isPartner|primePartner|partnerPromotionKey)\s*:\s*(true|false|")/,
      );
    }
    const sponsors = Object.values(VENDORS).filter((v) => v.isPartner);
    expect(sponsors.length).toBeGreaterThan(10);
  });

  it("a vendor's sponsor fields reach every app's preset", () => {
    const vendor = Object.values(VENDORS).find(
      (v) => v.isPartner && v.partnerPromotionKey === "shengsuanyun",
    )!;
    for (const presets of [
      providerPresets,
      codexProviderPresets,
      openclawProviderPresets,
    ] as { name: string; partnerPromotionKey?: string }[][]) {
      const preset = presets.find((p) => p.name === vendor.name);
      expect(preset?.partnerPromotionKey).toBe("shengsuanyun");
    }
  });

  it("preset source stays within 50% of the pre-REF-13 size (10,746 lines)", () => {
    const total =
      PRESET_FILES.reduce((n, f) => n + lines(f), 0) +
      lines("vendors") +
      lines("presetFactory");
    expect(total).toBeLessThanOrEqual(5373);
  });
});
