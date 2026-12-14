import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { universalProviderPresets } from "@/config/universalProviderPresets";
import { getIcon, getIconMetadata, hasIcon } from "@/icons/extracted";
import {
  DARK_MUTED_BACKGROUND,
  MIN_ICON_CONTRAST,
  contrastRatio,
} from "@/lib/iconContrast";

import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";

interface CatalogEntry {
  name: string;
  nameKey?: string;
  websiteUrl?: string;
  apiKeyUrl?: string;
  category?: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  endpointCandidates?: string[];
  icon?: string;
  iconColor?: string;
}

/** Every provider preset catalog, keyed by app. */
const CATALOGS: Record<string, readonly CatalogEntry[]> = {
  claude: providerPresets,
  claudeDesktop: claudeDesktopProviderPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  opencode: opencodeProviderPresets,
  openclaw: openclawProviderPresets,
  hermes: hermesProviderPresets,
  universal: universalProviderPresets,
};

const allEntries = Object.entries(CATALOGS).flatMap(([app, presets]) =>
  presets.map((preset) => ({ app, preset })),
);

const stripTrailingSlash = (url: string) => url.replace(/\/+$/, "");
const endsWithV1 = (url: string) => /\/v1$/.test(stripTrailingSlash(url));

/**
 * OpenCode / OpenClaw / Hermes write the preset URL straight into the CLI
 * config (no proxy rewriting), so the base path must match what each SDK
 * appends:
 * - @ai-sdk/anthropic posts to `${baseURL}/messages` -> base must end in /v1
 * - OpenClaw anthropic-messages / Hermes anthropic_messages use the Anthropic
 *   SDK, which appends /v1/messages -> base must NOT end in /v1
 */
describe("preset catalogs: per-protocol base-URL paths", () => {
  // Explicit exceptions (name -> reason). Keep empty unless a vendor documents
  // a non-standard path.
  const OPENCODE_ANTHROPIC_EXCEPTIONS: Record<string, string> = {};

  it.each(
    opencodeProviderPresets
      .filter((p) => p.settingsConfig.npm === "@ai-sdk/anthropic")
      .filter((p) => !(p.name in OPENCODE_ANTHROPIC_EXCEPTIONS))
      .map((p) => [p.name, p.settingsConfig.options?.baseURL ?? ""] as const),
  )("OpenCode @ai-sdk/anthropic %s baseURL ends in /v1", (_name, baseURL) => {
    expect(endsWithV1(baseURL)).toBe(true);
  });

  it.each(
    openclawProviderPresets
      .filter((p) => p.settingsConfig.api === "anthropic-messages")
      .map((p) => [p.name, p.settingsConfig.baseUrl ?? ""] as const),
  )(
    "OpenClaw anthropic-messages %s baseUrl does not end in /v1",
    (_name, baseUrl) => {
      expect(endsWithV1(baseUrl)).toBe(false);
    },
  );

  it.each(
    hermesProviderPresets
      .filter((p) => p.settingsConfig.api_mode === "anthropic_messages")
      .map((p) => [p.name, p.settingsConfig.base_url ?? ""] as const),
  )(
    "Hermes anthropic_messages %s base_url does not end in /v1",
    (_name, baseUrl) => {
      expect(endsWithV1(baseUrl)).toBe(false);
    },
  );

  it("OpenClaw Kimi For Coding targets the coding endpoint", () => {
    const preset = openclawProviderPresets.find(
      (p) => p.name === "Kimi For Coding",
    );
    expect(preset?.settingsConfig.baseUrl).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.templateValues?.baseUrl?.placeholder).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.templateValues?.baseUrl?.defaultValue).toBe(
      "https://api.kimi.com/coding/v1",
    );
    expect(preset?.settingsConfig.models?.[0]?.contextWindow).toBe(262144);
  });

  it("Hermes Nvidia uses the OpenAI-compatible /v1 base", () => {
    const preset = hermesProviderPresets.find((p) => p.name === "Nvidia");
    expect(preset?.settingsConfig.base_url).toBe(
      "https://integrate.api.nvidia.com/v1",
    );
  });
});

/**
 * Backend seed pricing table (USD per 1M tokens), parsed from
 * `MODEL_PRICING_SEED` in src-tauri/src/database/schema/pricing_seed.rs.
 */
function loadBackendPricing(): Map<string, { input: number; output: number }> {
  const source = readFileSync(
    resolve(__dirname, "../../src-tauri/src/database/schema/pricing_seed.rs"),
    "utf8",
  );
  const start = source.indexOf("const MODEL_PRICING_SEED:");
  const end = source.indexOf("\n];", start);
  const body = source.slice(start, end);
  const tuple =
    /\(\s*"([^"]+)",\s*"[^"]*",\s*"([\d.]+)",\s*"([\d.]+)",\s*"[\d.]+",\s*"[\d.]+",?\s*\)/g;
  const table = new Map<string, { input: number; output: number }>();
  for (const m of body.matchAll(tuple)) {
    table.set(m[1], { input: Number(m[2]), output: Number(m[3]) });
  }
  return table;
}

/** Map an OpenClaw model id onto the backend table's model_id convention. */
const normalizeModelId = (id: string) =>
  id
    .toLowerCase()
    .replace(/^.*\//, "")
    .replace(/^(global|us|eu|apac)\.anthropic\./, "")
    .replace(/^anthropic\./, "")
    .replace(/-v\d+:\d+$/, "");

const openclawModels = openclawProviderPresets.flatMap((preset) =>
  (preset.settingsConfig.models ?? []).map((model) => ({
    preset: preset.name,
    id: model.id,
    cost: model.cost,
  })),
);

describe("OpenClaw preset costs (USD per 1M tokens)", () => {
  it.each(
    openclawModels
      .filter((m) => m.cost)
      .map((m) => [`${m.preset} / ${m.id}`, m.cost!] as const),
  )("%s: non-zero costs are >= 0.01", (_label, cost) => {
    for (const value of [cost.input, cost.output]) {
      if (value) expect(value).toBeGreaterThanOrEqual(0.01);
    }
  });

  const backend = loadBackendPricing();

  it("parses the backend pricing table", () => {
    expect(backend.get("glm-5.1")).toEqual({ input: 1.4, output: 4.4 });
    expect(backend.get("minimax-m2.7")).toEqual({ input: 0.3, output: 1.2 });
    expect(backend.get("claude-haiku-4-5-20251001")).toEqual({
      input: 1,
      output: 5,
    });
  });

  // Models whose OpenClaw cost must track the backend table exactly. Other
  // vendors may legitimately price models differently, so this is opt-in.
  const PRICED_FROM_BACKEND = new Set([
    "glm-5.1",
    "minimax-m2.7",
    "claude-haiku-4-5-20251001",
  ]);

  it.each(
    openclawModels
      .filter((m) => m.cost && PRICED_FROM_BACKEND.has(normalizeModelId(m.id)))
      .map((m) => [`${m.preset} / ${m.id}`, m] as const),
  )("%s matches the backend pricing table", (_label, model) => {
    const expected = backend.get(normalizeModelId(model.id))!;
    expect({ input: model.cost!.input, output: model.cost!.output }).toEqual(
      expected,
    );
  });

  it("AWS Bedrock Haiku uses the 20251001 inference-profile id", () => {
    const bedrock = openclawProviderPresets.find(
      (p) => p.name === "AWS Bedrock",
    );
    const haiku = bedrock?.settingsConfig.models?.find((m) =>
      m.id.includes("haiku"),
    );
    expect(haiku?.id).toBe("global.anthropic.claude-haiku-4-5-20251001-v1:0");
    expect(haiku?.cost).toEqual({
      input: 1,
      output: 5,
      cacheRead: 0.1,
      cacheWrite: 1.25,
    });
    for (const model of bedrock?.settingsConfig.models ?? []) {
      expect(model.id.startsWith("global.anthropic.")).toBe(true);
    }
  });
});

describe("preset catalogs: monochrome icon colors", () => {
  const usesCurrentColor = (icon?: string) =>
    !!icon && getIcon(icon).includes("currentColor");

  it.each(
    allEntries
      .filter(({ preset }) => usesCurrentColor(preset.icon))
      .map(({ app, preset }) => [
        `${app} / ${preset.name}`,
        preset.iconColor ?? getIconMetadata(preset.icon!)?.defaultColor,
      ]),
  )(
    "%s: currentColor icon color is legible on the dark tile",
    (_label, color) => {
      const ratio = color ? contrastRatio(color, DARK_MUTED_BACKGROUND) : null;
      if (ratio !== null) {
        expect(ratio).toBeGreaterThanOrEqual(MIN_ICON_CONTRAST);
      }
    },
  );
});

const LOCALES: Record<string, unknown> = { en, zh, "zh-TW": zhTW, ja };

const hasLocaleKey = (locale: unknown, key: string) =>
  key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      locale,
    ) !== undefined;

/** The URL each app actually writes as the provider base URL. */
function baseUrlOf(app: string, preset: unknown): string | undefined {
  const p = preset as Record<string, any>;
  switch (app) {
    case "claude":
      return p.settingsConfig?.env?.ANTHROPIC_BASE_URL;
    case "claudeDesktop":
      return p.baseUrl;
    case "codex":
      return /^base_url\s*=\s*"([^"]*)"/m.exec(p.config ?? "")?.[1];
    case "gemini":
      return p.settingsConfig?.env?.GOOGLE_GEMINI_BASE_URL ?? p.baseURL;
    case "opencode":
      return p.settingsConfig?.options?.baseURL;
    case "openclaw":
      return p.settingsConfig?.baseUrl;
    case "hermes":
      return p.settingsConfig?.base_url;
    default:
      return undefined;
  }
}

const isTemplated = (url: string) => url.includes("${") || url.includes("{");
const pathShape = (url: string) =>
  new URL(url).pathname.replace(/\/+$/, "") || "/";

// Promotion keys that drive behaviour instead of a promo text.
const BEHAVIOUR_PROMOTION_KEYS = new Set(["google-official"]);

describe("preset catalogs: shared invariants", () => {
  it.each(Object.entries(CATALOGS))("%s: names are unique", (_app, presets) => {
    const names = presets.map((p) => p.name);
    const duplicates = names.filter((n, i) => names.indexOf(n) !== i);
    expect(duplicates).toEqual([]);
  });

  const withCategory = allEntries.filter(({ app }) => app !== "universal");
  it.each(
    withCategory.map(({ app, preset }) => [`${app} / ${preset.name}`, preset]),
  )("%s: has a category", (_label, preset) => {
    expect(preset.category).toBeTruthy();
  });

  it.each(
    allEntries
      .filter(({ preset }) => preset.icon)
      .map(({ app, preset }) => [`${app} / ${preset.name}`, preset.icon!]),
  )("%s: icon %s exists", (_label, icon) => {
    expect(hasIcon(icon)).toBe(true);
  });

  it.each(
    allEntries
      .filter(({ preset }) => preset.isPartner)
      .map(({ app, preset }) => [`${app} / ${preset.name}`, preset]),
  )("%s: partner has a promotion key", (_label, preset) => {
    expect(preset.partnerPromotionKey).toBeTruthy();
  });

  it.each(
    allEntries.flatMap(({ app, preset }) => {
      const keys: string[] = [];
      if (preset.nameKey) keys.push(preset.nameKey);
      if (
        preset.partnerPromotionKey &&
        !BEHAVIOUR_PROMOTION_KEYS.has(preset.partnerPromotionKey)
      ) {
        keys.push(
          `providerForm.partnerPromotion.${preset.partnerPromotionKey}`,
        );
      }
      return keys.map((key) => [`${app} / ${preset.name}`, key]);
    }),
  )("%s: i18n key %s exists in every locale", (_label, key) => {
    for (const [lang, locale] of Object.entries(LOCALES)) {
      expect(hasLocaleKey(locale, key), `${lang}: ${key}`).toBe(true);
    }
  });

  it.each(
    allEntries.flatMap(({ app, preset }) =>
      [
        preset.websiteUrl,
        preset.apiKeyUrl,
        baseUrlOf(app, preset),
        ...(preset.endpointCandidates ?? []),
      ]
        .filter((url): url is string => !!url && !isTemplated(url))
        .map((url) => [`${app} / ${preset.name}`, url]),
    ),
  )("%s: %s is an https URL", (_label, url) => {
    expect(new URL(url).protocol).toBe("https:");
  });

  it.each(
    allEntries.flatMap(({ app, preset }) => {
      const base = baseUrlOf(app, preset);
      if (!base || isTemplated(base)) return [];
      return (preset.endpointCandidates ?? [])
        .filter((url) => !isTemplated(url))
        .map((url) => [`${app} / ${preset.name}`, url, base]);
    }),
  )(
    "%s: endpoint candidate %s has the same path as %s",
    (_label, candidate, base) => {
      expect(pathShape(candidate)).toBe(pathShape(base));
    },
  );
});

describe("preset catalogs: suggestedDefaults reference declared models", () => {
  it.each(
    openclawProviderPresets
      .filter((p) => p.suggestedDefaults)
      .map((p) => [p.name, p] as const),
  )("OpenClaw %s", (_name, preset) => {
    const ids = new Set((preset.settingsConfig.models ?? []).map((m) => m.id));
    const defaults = preset.suggestedDefaults!;
    const refs = [
      defaults.model?.primary,
      ...(defaults.model?.fallbacks ?? []),
      ...Object.keys(defaults.modelCatalog ?? {}),
    ].filter((ref): ref is string => !!ref);
    for (const ref of refs) {
      const modelId = ref.slice(ref.indexOf("/") + 1);
      expect(ids.has(modelId), ref).toBe(true);
    }
  });

  it.each(
    hermesProviderPresets
      .filter((p) => p.suggestedDefaults && p.settingsConfig.models?.length)
      .map((p) => [p.name, p] as const),
  )("Hermes %s", (_name, preset) => {
    const ids = (preset.settingsConfig.models ?? []).map((m) => m.id);
    expect(ids).toContain(preset.suggestedDefaults!.model.default);
  });
});

describe("preset catalogs: Claude Desktop mirrors Claude Code", () => {
  const claudeByName = new Map(providerPresets.map((p) => [p.name, p]));
  it.each(
    claudeDesktopProviderPresets
      .filter((p) => claudeByName.has(p.name))
      .map((p) => [p.name, p] as const),
  )("%s shares base URL and partner metadata", (name, desktop) => {
    const claude = claudeByName.get(name)!;
    const claudeBase = baseUrlOf("claude", claude);
    if (claudeBase && desktop.baseUrl) {
      expect(desktop.baseUrl.replace(/\/+$/, "")).toBe(
        claudeBase.replace(/\/+$/, ""),
      );
    }
    expect(desktop.websiteUrl).toBe(claude.websiteUrl);
    expect(desktop.partnerPromotionKey).toBe(claude.partnerPromotionKey);
    expect(desktop.icon).toBe(claude.icon);
  });
});
