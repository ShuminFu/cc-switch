/**
 * Snapshot of every exported preset array (CCS-212).
 *
 * The preset registry refactor must keep these snapshots unchanged: the
 * per-app preset arrays generated from src/config/vendors must be identical
 * to the hand-written arrays they replace.
 */
import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

const PRESETS = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
} as const;

describe("provider preset snapshots (CCS-212)", () => {
  for (const [app, presets] of Object.entries(PRESETS)) {
    it(`${app} presets are unchanged`, () => {
      expect(presets).toMatchSnapshot();
    });
  }
});
