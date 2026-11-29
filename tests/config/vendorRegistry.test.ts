import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import type { HermesModel } from "@/config/hermesProviderPresets";
import {
  VENDORS,
  apiKeyTemplateValues,
  baseUrlTemplateValues,
  buildClaudePreset,
  vendorBaseUrl,
} from "@/config/vendors";
import {
  PRESET_MODELS,
  presetModelName,
  resolveOpenClawPresetModel,
  resolvePresetModel,
} from "@/config/presetModels";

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
      settingsConfig: {
        env: { ANTHROPIC_BASE_URL: "https://example.invalid" },
      },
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
    expect(baseUrlTemplateValues("x")).not.toBe(baseUrlTemplateValues("x"));
    expect(
      baseUrlTemplateValues("https://a.example", "sk-", "baseURL"),
    ).toEqual({
      baseURL: {
        label: "Base URL",
        placeholder: "https://a.example",
        defaultValue: "https://a.example",
        editorValue: "",
      },
      apiKey: { label: "API Key", placeholder: "sk-", editorValue: "" },
    });
  });

  it("never copies the vendor base URL onto a preset", () => {
    const vendor = { ...VENDORS.packycode, baseUrl: "https://root.invalid" };
    const preset = buildClaudePreset(vendor, { settingsConfig: { env: {} } });
    expect(preset).not.toHaveProperty("baseUrl");
    expect(vendorBaseUrl(vendor)).toBe("https://root.invalid");
    expect(vendorBaseUrl(vendor, true)).toBe("https://root.invalid/v1");
    expect(() =>
      vendorBaseUrl({ name: "X", websiteUrl: "https://x.invalid" }),
    ).toThrow(/no base URL/);
  });
});

describe("shared preset models (CCS-212)", () => {
  it("resolves bare ids and fills in missing names", () => {
    expect(resolvePresetModel("gpt-5.5")).toEqual({
      id: "gpt-5.5",
      name: PRESET_MODELS["gpt-5.5"].name,
    });
    expect(
      resolvePresetModel<HermesModel>({ id: "gpt-5.5", context_length: 1 }),
    ).toEqual({
      id: "gpt-5.5",
      name: presetModelName("gpt-5.5"),
      context_length: 1,
    });
    expect(resolvePresetModel({ id: "x", name: "Custom" })).toEqual({
      id: "x",
      name: "Custom",
    });
    expect(() => resolvePresetModel("no-such-model")).toThrow(
      /Unknown preset model/,
    );
  });

  it("gives OpenClaw bare ids the table metadata", () => {
    expect(resolveOpenClawPresetModel("claude-opus-4-8")).toEqual({
      id: "claude-opus-4-8",
      ...PRESET_MODELS["claude-opus-4-8"],
    });
  });
});
