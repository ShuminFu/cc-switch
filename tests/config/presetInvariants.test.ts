import { describe, expect, it } from "vitest";
import TOML from "smol-toml";
import { getPresetEntries, type PresetEntry } from "@/config/presetRegistry";
import { ALL_APP_IDS } from "@/config/apps";
import type { AppId } from "@/lib/api/types";
import { hasIcon } from "@/icons/extracted";
import { applyTemplateValues } from "@/utils/providerConfigUtils";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import ja from "@/i18n/locales/ja.json";

/**
 * Cross-preset invariants (CCS-087): every exported preset of every app,
 * through the preset registry. Each rule has an explicit exceptions list of
 * `<app>:<slug>` ids with the reason; fix the preset and delete its entry.
 * The list should only shrink.
 */

type AnyPreset = Record<string, unknown> & {
  name: string;
  settingsConfig?: unknown;
  templateValues?: Record<string, { defaultValue?: string }>;
};

const LOCALES: Record<string, unknown> = {
  en,
  zh,
  "zh-TW": zhTW,
  ja,
};

/** Rule exceptions: preset id -> why it is still allowed. */
const EXCEPTIONS = {
  icon: {
    // No "together" icon is bundled yet; the card falls back to initials.
    "hermes:together-ai": "no bundled Together AI icon",
  } as Record<string, string>,
  localeKey: {
    // The official Google entry signs in with OAuth and never renders the
    // API-key promotion text.
    "gemini:google-official": "promotion text never shown (OAuth login)",
  } as Record<string, string>,
  anthropicV1: {
    // DashScope international documents the /v1 suffix for OpenClaw; the
    // CN Token Plan entry deliberately has none (see the preset comment).
    "openclaw:qwencloud": "vendor docs give …/apps/anthropic/v1",
    "openclaw:qwencloud-for-coding": "vendor docs give …/apps/anthropic/v1",
    "openclaw:qwencloud-token-plan": "vendor docs give …/apps/anthropic/v1",
    // Unverified: every other OpenClaw anthropic-messages preset (and the
    // Claude/Hermes entries of these vendors) has no /v1. Check the vendor
    // docs, then fix or move to the documented list above.
    "openclaw:compshare": "unverified /v1, review",
    "openclaw:compshare-coding-plan": "unverified /v1, review",
    "openclaw:crazyrouter": "unverified /v1, review",
  } as Record<string, string>,
};

const entries = (appId: AppId) =>
  getPresetEntries(appId) as unknown as PresetEntry<AnyPreset>[];

const allEntries = () =>
  ALL_APP_IDS.flatMap((appId) =>
    entries(appId).map((entry) => ({ appId, ...entry })),
  );

const lookup = (tree: unknown, key: string) =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      tree,
    );

/** Settings exactly as the add form saves them for an untouched preset. */
const savedConfig = (appId: AppId, preset: AnyPreset) =>
  appId === "claude"
    ? applyTemplateValues(preset.settingsConfig, preset.templateValues as never)
    : (preset.settingsConfig ?? preset);

describe("preset invariants (CCS-087)", () => {
  it("covers every app and a large preset set", () => {
    const all = allEntries();
    expect(new Set(all.map((e) => e.appId)).size).toBe(ALL_APP_IDS.length);
    expect(all.length).toBeGreaterThan(300);
  });

  it("env values are strings (Claude Code reads them as strings)", () => {
    const bad: string[] = [];
    for (const { id, preset } of allEntries()) {
      const env = (preset.settingsConfig as { env?: Record<string, unknown> })
        ?.env;
      for (const [key, value] of Object.entries(env ?? {})) {
        if (typeof value !== "string") bad.push(`${id} ${key}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it("icons exist", () => {
    const bad = allEntries()
      .filter(({ id, preset }) => {
        const icon = preset.icon as string | undefined;
        return icon && !hasIcon(icon) && !(id in EXCEPTIONS.icon);
      })
      .map(({ id, preset }) => `${id} ${preset.icon}`);
    expect(bad).toEqual([]);
  });

  it("nameKey and partner promotion keys exist in all four locales", () => {
    const bad: string[] = [];
    for (const { id, preset } of allEntries()) {
      if (id in EXCEPTIONS.localeKey) continue;
      const keys: string[] = [];
      if (typeof preset.nameKey === "string") keys.push(preset.nameKey);
      if (typeof preset.partnerPromotionKey === "string") {
        keys.push(
          `providerForm.partnerPromotion.${preset.partnerPromotionKey}`,
        );
      }
      for (const key of keys) {
        for (const [locale, tree] of Object.entries(LOCALES)) {
          if (typeof lookup(tree, key) !== "string") {
            bad.push(`${id} ${locale} ${key}`);
          }
        }
      }
    }
    expect(bad).toEqual([]);
  });

  it("no saved config carries a literal ${...} placeholder", () => {
    // Only the Claude form has template inputs; elsewhere a placeholder
    // would be saved verbatim (F5-04).
    const bad = allEntries()
      .filter(({ appId, preset }) =>
        JSON.stringify(savedConfig(appId, preset)).includes("${"),
      )
      .map(({ id }) => id);
    expect(bad).toEqual([]);
  });

  it("every Codex preset's config.toml parses", () => {
    const bad: string[] = [];
    for (const { id, preset } of entries("codex")) {
      const config = preset.config;
      if (typeof config !== "string" || !config.trim()) continue;
      try {
        TOML.parse(config);
      } catch (error) {
        bad.push(`${id}: ${String(error).split("\n")[0]}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it("no Claude Desktop preset combines direct mode with ANTHROPIC_API_KEY", () => {
    // Direct mode needs ANTHROPIC_AUTH_TOKEN; the backend rejects the
    // combination on save (F5-01).
    const bad = entries("claude-desktop")
      .filter(
        ({ preset }) =>
          preset.mode === "direct" &&
          preset.apiKeyField === "ANTHROPIC_API_KEY",
      )
      .map(({ id }) => id);
    expect(bad).toEqual([]);
  });

  it("Anthropic-messages base URLs do not end in /v1 (the client adds it)", () => {
    const bad: string[] = [];
    for (const { id, preset } of entries("openclaw")) {
      const sc = preset.settingsConfig as { api?: string; baseUrl?: string };
      if (
        sc?.api === "anthropic-messages" &&
        /\/v1\/?$/.test(sc.baseUrl ?? "")
      ) {
        if (!(id in EXCEPTIONS.anthropicV1)) bad.push(`${id} ${sc.baseUrl}`);
      }
    }
    for (const { id, preset } of entries("hermes")) {
      const sc = preset.settingsConfig as {
        api_mode?: string;
        base_url?: string;
      };
      if (
        sc?.api_mode === "anthropic_messages" &&
        /\/v1\/?$/.test(sc.base_url ?? "")
      ) {
        if (!(id in EXCEPTIONS.anthropicV1)) bad.push(`${id} ${sc.base_url}`);
      }
    }
    expect(bad).toEqual([]);
  });

  it("the exceptions list only names presets that exist and still need it", () => {
    const byId = new Map(allEntries().map((e) => [e.id, e]));
    for (const list of Object.values(EXCEPTIONS)) {
      for (const id of Object.keys(list)) expect(byId.has(id), id).toBe(true);
    }
    for (const id of Object.keys(EXCEPTIONS.icon)) {
      expect(hasIcon(byId.get(id)!.preset.icon as string), id).toBe(false);
    }
    for (const id of Object.keys(EXCEPTIONS.anthropicV1)) {
      const sc = byId.get(id)!.preset.settingsConfig as {
        baseUrl?: string;
        base_url?: string;
      };
      expect(sc.baseUrl ?? sc.base_url, id).toMatch(/\/v1\/?$/);
    }
  });

  it("no preset uses the invalid Haiku 4.5 id claude-haiku-4-5-20251022", () => {
    const bad = allEntries()
      .filter(({ preset }) =>
        JSON.stringify(preset).includes("claude-haiku-4-5-20251022"),
      )
      .map(({ id }) => id);
    expect(bad).toEqual([]);
  });
});

/** Facts pinned from defects found by hand (CCS-087 evidence). */
describe("pinned preset facts (CCS-087)", () => {
  const find = (appId: AppId, id: string) => {
    const entry = entries(appId).find((e) => e.id === `${appId}:${id}`);
    expect(entry, `${appId}:${id}`).toBeDefined();
    return entry!.preset;
  };

  it("OpenClaw Kimi For Coding uses the coding endpoint and its real context window", () => {
    const sc = find("openclaw", "kimi-for-coding").settingsConfig as {
      baseUrl: string;
      api: string;
      models: Array<{ id: string; contextWindow?: number }>;
    };
    expect(sc.baseUrl).toBe("https://api.kimi.com/coding/v1");
    expect(sc.api).toBe("openai-completions");
    expect(
      sc.models.find((m) => m.id === "kimi-for-coding")?.contextWindow,
    ).toBe(262144);
  });

  it("Hermes Nvidia (chat completions) points at the /v1 API root", () => {
    const sc = find("hermes", "nvidia").settingsConfig as {
      base_url: string;
      api_mode: string;
    };
    expect(sc.api_mode).toBe("chat_completions");
    expect(sc.base_url).toBe("https://integrate.api.nvidia.com/v1");
  });

  it("OpenCode AWS Bedrock and KAT-Coder start with real values or empty fields", () => {
    const bedrock = find("opencode", "aws-bedrock").settingsConfig as {
      options: Record<string, string>;
    };
    expect(bedrock.options.region).toBe("us-west-2");
    expect(bedrock.options.accessKeyId).toBe("");
    expect(bedrock.options.secretAccessKey).toBe("");
    for (const appId of ["opencode", "openclaw", "hermes", "pi"] as const) {
      expect(
        JSON.stringify(find(appId, "kat-coder").settingsConfig),
      ).not.toContain("${");
    }
  });
});
