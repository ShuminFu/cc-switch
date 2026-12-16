import { describe, expect, it, vi } from "vitest";

// CCS-098 / F5-16: a fixture list with a hidden preset ahead of a visible one.
vi.mock("@/config/claudeProviderPresets", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/config/claudeProviderPresets")>();
  return {
    ...actual,
    providerPresets: [
      {
        name: "Retired Relay",
        hidden: true,
        websiteUrl: "https://retired.example.com",
        settingsConfig: { env: {} },
      },
      {
        name: "Live Relay",
        websiteUrl: "https://live.example.com",
        settingsConfig: { env: {} },
      },
    ],
  };
});

import { findPresetEntry, getPresetEntries } from "@/config/presetRegistry";

describe("hidden presets (CCS-098)", () => {
  it("the form's preset list and the add dialog's lookup resolve the same object", () => {
    // ProviderForm lists getPresetEntries(appId) and submits entry.id as
    // presetId; AddProviderDialog resolves that id with findPresetEntry.
    const listed = getPresetEntries("claude");
    expect(listed.map((entry) => entry.preset.name)).toEqual(["Live Relay"]);
    const chosen = listed[0];
    expect(chosen.id).toBe("claude:live-relay");
    expect(findPresetEntry("claude", chosen.id)?.preset).toBe(chosen.preset);
    // The hidden preset neither shifts ids nor resolves.
    expect(findPresetEntry("claude", "claude:retired-relay")).toBeUndefined();
  });
});
