import { describe, expect, it } from "vitest";
import { mergePresetFeed, type PresetFeedPayload } from "@/config/presetFeed";
import { applyPresetFeed } from "@/config/presetFeedApply";
import { providerPresets } from "@/config/claudeProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";

type P = {
  name: string;
  websiteUrl: string;
  apiKeyUrl?: string;
  settingsConfig: Record<string, unknown>;
};

const bundled: P[] = [
  {
    name: "A",
    websiteUrl: "https://a.example",
    settingsConfig: { env: { URL: "https://api.a.example" } },
  },
  { name: "B", websiteUrl: "https://b.example", settingsConfig: {} },
];

describe("preset feed merge (FEAT-05)", () => {
  it("returns the bundled presets unchanged without a feed", () => {
    expect(mergePresetFeed(bundled, "claude", null)).toEqual(bundled);
  });

  it("applies vendor metadata and modifies presets by name", () => {
    const payload: PresetFeedPayload = {
      schema: 1,
      vendors: {
        A: {
          apiKeyUrl: "https://a.example/keys",
          // not a vendor field: ignored
          ...({ settingsConfig: { evil: true } } as object),
        },
      },
      presets: {
        claude: [
          { name: "B", settingsConfig: { env: { URL: "https://new" } } },
        ],
      },
    };
    const merged = mergePresetFeed(bundled, "claude", payload);
    expect(merged[0].apiKeyUrl).toBe("https://a.example/keys");
    expect(merged[0].settingsConfig).toBe(bundled[0].settingsConfig);
    expect(merged[1].settingsConfig).toEqual({ env: { URL: "https://new" } });
    // bundled objects are not mutated
    expect(bundled[1].settingsConfig).toEqual({});
  });

  it("appends only complete new presets, for the right app only", () => {
    const payload: PresetFeedPayload = {
      schema: 1,
      presets: {
        claude: [
          { name: "C", websiteUrl: "https://c.example", settingsConfig: {} },
          { name: "Incomplete" },
        ],
        codex: [{ name: "D", websiteUrl: "https://d", settingsConfig: {} }],
      },
    };
    const names = mergePresetFeed(bundled, "claude", payload).map(
      (p) => p.name,
    );
    expect(names).toEqual(["A", "B", "C"]);
  });

  it("applies to the exported arrays in place and restores them", () => {
    const before = providerPresets.length;
    const firstName = opencodeProviderPresets[0].name;
    applyPresetFeed({
      schema: 1,
      vendors: { [firstName]: { websiteUrl: "https://feed.example" } },
      presets: {
        claude: [
          {
            name: "Feed Vendor",
            websiteUrl: "https://feed.example",
            settingsConfig: { env: {} },
          },
        ],
      },
    });
    expect(providerPresets).toHaveLength(before + 1);
    expect(providerPresets.at(-1)?.name).toBe("Feed Vendor");
    expect(opencodeProviderPresets[0].websiteUrl).toBe("https://feed.example");

    applyPresetFeed(null);
    expect(providerPresets).toHaveLength(before);
    expect(opencodeProviderPresets[0].websiteUrl).not.toBe(
      "https://feed.example",
    );
  });
});
