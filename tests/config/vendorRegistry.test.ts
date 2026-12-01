import { describe, expect, it } from "vitest";
import { VENDORS, VENDOR_META_KEYS } from "@/config/vendors/registry";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

const all: Record<string, { name: string }[]> = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
};

describe("vendor registry (REF-18)", () => {
  it("every registry vendor's metadata is identical in every app's preset", () => {
    const mismatches: string[] = [];
    for (const [app, presets] of Object.entries(all)) {
      for (const preset of presets) {
        const meta = (
          VENDORS as unknown as Record<string, Record<string, unknown>>
        )[preset.name];
        if (!meta) continue;
        for (const [field, value] of Object.entries(meta)) {
          if ((preset as Record<string, unknown>)[field] !== value) {
            mismatches.push(`${app}/${preset.name}.${field}`);
          }
        }
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("registry entries are used by at least two apps and are JSON-serialisable", () => {
    for (const name of Object.keys(VENDORS)) {
      const users = Object.values(all).filter((presets) =>
        presets.some((p) => p.name === name),
      );
      expect(users.length, name).toBeGreaterThanOrEqual(2);
    }
    expect(JSON.parse(JSON.stringify(VENDORS))).toEqual(VENDORS);
  });

  it("registry.json only uses known fields and categories", () => {
    const categories = [
      "official",
      "cn_official",
      "cloud_provider",
      "aggregator",
      "third_party",
      "custom",
    ];
    for (const [name, meta] of Object.entries(VENDORS)) {
      expect(typeof meta.websiteUrl, name).toBe("string");
      for (const key of Object.keys(meta)) {
        expect(VENDOR_META_KEYS as readonly string[], name).toContain(key);
      }
      if (meta.category) expect(categories, name).toContain(meta.category);
    }
  });
});
