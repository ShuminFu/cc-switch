import { findPresetById } from "@/config/presetIds";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { ClaudeDesktopProviderForm } from "../ClaudeDesktopProviderForm";
import { envField } from "./shared";
import type { StandaloneProviderFormStrategy } from "./types";

/** Claude Desktop has its own route-mapping form. */
export const claudeDesktopStrategy: StandaloneProviderFormStrategy = {
  kind: "standalone",
  appId: "claude-desktop",
  Form: ClaudeDesktopProviderForm,
  endpointCandidates: (presetId) => {
    const preset = findPresetById(
      "claude-desktop",
      claudeDesktopProviderPresets,
      presetId,
    );
    if (!preset) return [];
    return [
      ...(Array.isArray(preset.endpointCandidates)
        ? preset.endpointCandidates
        : []),
      preset.baseUrl,
    ];
  },
  configEndpoints: (settingsConfig) =>
    envField(settingsConfig, "ANTHROPIC_BASE_URL"),
};
