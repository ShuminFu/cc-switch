import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { universalProviderPresets } from "@/config/universalProviderPresets";

/**
 * REF-13 guardrail: preset data must stay byte-for-byte identical while the
 * per-app preset files are migrated to a shared vendor registry. Update the
 * snapshots (`vitest -u`) only for intentional preset changes.
 */
const sets = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
  universal: universalProviderPresets,
};

// Functions (e.g. dynamic template helpers) are not serialisable; record
// their presence so the snapshot still notices if one disappears.
const serialisable = (value: unknown) =>
  JSON.parse(
    JSON.stringify(value, (_k, v) => (typeof v === "function" ? "[fn]" : v)),
  );

describe("provider preset snapshots", () => {
  for (const [name, presets] of Object.entries(sets)) {
    it(`${name} presets are unchanged`, () => {
      expect(serialisable(presets)).toMatchSnapshot();
    });
  }
});
