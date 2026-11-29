import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import {
  VENDORS,
  anthropicEnv,
  apiKeyTemplateValues,
  buildClaudePreset,
} from "@/config/vendors";

const ALL: Array<Array<{ name: string }>> = [
  providerPresets,
  claudeDesktopProviderPresets,
  codexProviderPresets,
  geminiProviderPresets,
  hermesProviderPresets,
  openclawProviderPresets,
  opencodeProviderPresets,
];

describe("vendor registry (CCS-212)", () => {
  it("every registered vendor is used by at least two apps", () => {
    for (const vendor of Object.values(VENDORS)) {
      const apps = ALL.filter((presets) =>
        presets.some((preset) => preset.name === vendor.name),
      );
      expect(apps.length, vendor.name).toBeGreaterThanOrEqual(2);
    }
  });

  it("builders merge vendor metadata with app fields", () => {
    const preset = buildClaudePreset(VENDORS.packycode, {
      settingsConfig: anthropicEnv("https://example.invalid"),
    });
    expect(preset).toMatchObject({
      name: VENDORS.packycode.name,
      websiteUrl: VENDORS.packycode.websiteUrl,
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://example.invalid" },
      },
    });
  });

  it("template helpers return fresh objects", () => {
    expect(apiKeyTemplateValues()).not.toBe(apiKeyTemplateValues());
    expect(apiKeyTemplateValues("sk-...").apiKey.placeholder).toBe("sk-...");
    expect(anthropicEnv("x")).not.toBe(anthropicEnv("x"));
  });
});
