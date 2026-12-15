import { describe, expect, it, vi } from "vitest";
import {
  geminiPresetSchema,
  loadPresetTable,
  validatePresetTable,
} from "@/config/presets/schema";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";

describe("preset table validation (FE-ARCH-34)", () => {
  // The Gemini table lives in upstream's TypeScript shape again (CCS-045), so
  // upstream preset changes merge without conflicts; the schema still checks
  // it.
  it("the shipped Gemini table validates without issues", () => {
    const { presets, issues } = validatePresetTable(
      geminiPresetSchema,
      geminiProviderPresets,
    );
    expect(issues).toEqual([]);
    expect(presets).toEqual(geminiProviderPresets);
    const names = geminiProviderPresets.map((p) => p.name);
    expect(new Set(names).size).toBe(names.length);
  });

  it("skips malformed entries instead of failing the whole table", () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const loaded = loadPresetTable("gemini", geminiPresetSchema, [
      { name: "Good", websiteUrl: "", settingsConfig: { env: {} } },
      { name: "No config", websiteUrl: "" },
      {
        name: "Typo",
        websiteUrl: "",
        settingsConfig: { env: {} },
        ispartner: true,
      },
      {
        name: "Bad env",
        websiteUrl: "",
        settingsConfig: { env: { GEMINI_MODEL: 1 } },
      },
    ]);
    expect(loaded.map((p) => p.name)).toEqual(["Good"]);
    expect(warn).toHaveBeenCalledTimes(3);
    warn.mockRestore();
  });

  it("a non-array table yields no presets", () => {
    const { presets, issues } = validatePresetTable(geminiPresetSchema, {});
    expect(presets).toEqual([]);
    expect(issues).toHaveLength(1);
  });
});
