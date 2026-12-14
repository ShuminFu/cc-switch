import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

/**
 * CCS-199: guards the vendor-registry migration. Every resolved preset catalog
 * must stay identical unless a change is an intentional drift fix (then
 * update the snapshot in the same commit and say why).
 */
const catalogs = {
  claude: providerPresets,
  "claude-desktop": claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
};

describe("resolved preset catalogs", () => {
  for (const [app, presets] of Object.entries(catalogs)) {
    it(`${app} catalog is unchanged`, () => {
      expect(presets).toMatchSnapshot();
    });
  }
});
