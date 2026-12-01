import fs from "node:fs";
import { describe, expect, it } from "vitest";
import {
  PRESET_FEED_APPS,
  mergePresetFeed,
  type PresetFeedApp,
  type PresetFeedPayload,
} from "@/config/presetFeed";
import { applyPresetFeed } from "@/config/presetFeedApply";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import {
  VENDOR_APPS,
  VENDOR_ENTRY_KEYS,
  VENDOR_PROTOCOLS,
} from "@/config/vendors/registry";

const BUNDLED: Record<PresetFeedApp, readonly { name: string }[]> = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  hermes: hermesProviderPresets,
  openclaw: openclawProviderPresets,
  opencode: opencodeProviderPresets,
};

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

  it("a feed vendor entry with endpoints adds the vendor to every compatible app", () => {
    const payload: PresetFeedPayload = {
      schema: 1,
      vendors: {
        "Feed Relay": {
          websiteUrl: "https://relay.example",
          providerId: "feedrelay",
          endpoints: {
            anthropic: { baseUrl: "https://relay.example/anthropic" },
            openaiResponses: { baseUrl: "https://relay.example/v1" },
          },
          models: [{ id: "relay-1", name: "Relay 1" }],
        },
      },
    };
    const added = (app: PresetFeedApp) =>
      mergePresetFeed(BUNDLED[app], app, payload).filter(
        (p) => p.name === "Feed Relay",
      );
    expect(added("claude")).toHaveLength(1);
    expect(added("claudeDesktop")).toHaveLength(1);
    expect(added("codex")).toHaveLength(1);
    expect(added("openclaw")).toHaveLength(1);
    expect(added("opencode")).toHaveLength(1);
    expect(added("hermes")).toHaveLength(1);
    expect(added("gemini")).toHaveLength(0);
    const codex = added("codex")[0] as unknown as { config: string };
    expect(codex.config).toContain('base_url = "https://relay.example/v1"');
    const claw = added("openclaw")[0] as unknown as {
      settingsConfig: { api: string; baseUrl: string };
    };
    expect(claw.settingsConfig).toMatchObject({
      // OpenClaw prefers Anthropic Messages over Responses
      api: "anthropic-messages",
      baseUrl: "https://relay.example/anthropic",
    });
  });

  it("re-projects a registry vendor from the merged entry", () => {
    const payload: PresetFeedPayload = {
      schema: 1,
      vendors: {
        DeepSeek: {
          apiKeyUrl: "https://feed.example/keys",
          defaults: { codex: { protocol: "openaiChat", model: "deepseek-v9" } },
        },
      },
    };
    const codex = mergePresetFeed(BUNDLED.codex, "codex", payload).find(
      (p) => p.name === "DeepSeek",
    ) as unknown as {
      apiKeyUrl: string;
      config: string;
      codexChatReasoning?: unknown;
    };
    expect(codex.apiKeyUrl).toBe("https://feed.example/keys");
    expect(codex.config).toContain('model = "deepseek-v9"');
    // per-app overrides of the bundled entry still apply
    expect(codex.codexChatReasoning).toBeDefined();
    // the bundled registry is not modified
    expect(
      codexProviderPresets.find((p) => p.name === "DeepSeek")!.config,
    ).not.toContain("deepseek-v9");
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

describe("preset feed vendor schema (FEAT-05)", () => {
  it("the Rust feed validator accepts exactly the registry's fields, protocols and apps", () => {
    const rust = fs.readFileSync(
      "src-tauri/src/services/preset_feed.rs",
      "utf8",
    );
    const list = (constName: string) => {
      const m = new RegExp(
        `const ${constName}: &\\[&str\\] = &\\[([^\\]]*)\\]`,
      ).exec(rust);
      expect(m, constName).not.toBeNull();
      return [...m![1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
    };
    expect(list("VENDOR_KEYS")).toEqual([...VENDOR_ENTRY_KEYS]);
    expect(list("VENDOR_PROTOCOLS")).toEqual([...VENDOR_PROTOCOLS]);
    expect([...list("PRESET_APPS")].sort()).toEqual([...VENDOR_APPS].sort());
    expect([...PRESET_FEED_APPS].sort()).toEqual([...VENDOR_APPS].sort());
  });
});
