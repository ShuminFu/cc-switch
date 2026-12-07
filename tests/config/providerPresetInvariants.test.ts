import { describe, expect, it } from "vitest";
import { parse as parseToml } from "smol-toml";
import type { ProviderCategory } from "@/types";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

/** The fields every app's preset shares, loosely typed so bad inputs fit. */
export interface PresetLike {
  name: string;
  websiteUrl?: string;
  apiKeyUrl?: string;
  endpointCandidates?: string[];
  category?: string;
  templateValues?: Record<string, unknown>;
  hidden?: boolean;
}

interface PresetSuite {
  app: string;
  presets: readonly PresetLike[];
  /** Preset content in which `${VAR}` placeholders are substituted. */
  templatedContent: (preset: PresetLike) => unknown;
}

function suite<T extends PresetLike>(
  app: string,
  presets: readonly T[],
  templatedContent: (preset: T) => unknown,
): PresetSuite {
  return {
    app,
    presets,
    templatedContent: (preset) => templatedContent(preset as T),
  };
}

const SUITES: PresetSuite[] = [
  suite("claude", providerPresets, (preset) => preset.settingsConfig),
  suite("claude-desktop", claudeDesktopProviderPresets, (preset) => ({
    baseUrl: preset.baseUrl,
    modelRoutes: preset.modelRoutes,
  })),
  suite("codex", codexProviderPresets, (preset) => ({
    auth: preset.auth,
    config: preset.config,
  })),
  suite("gemini", geminiProviderPresets, (preset) => preset.settingsConfig),
  suite("opencode", opencodeProviderPresets, (preset) => preset.settingsConfig),
  suite("openclaw", openclawProviderPresets, (preset) => preset.settingsConfig),
  suite("hermes", hermesProviderPresets, (preset) => preset.settingsConfig),
];

// Keyed by ProviderCategory so adding or removing a category breaks the build
// until this list is updated.
const PROVIDER_CATEGORIES: Record<ProviderCategory, true> = {
  official: true,
  cn_official: true,
  cloud_provider: true,
  aggregator: true,
  third_party: true,
  custom: true,
  omo: true,
  "omo-slim": true,
};
const KNOWN_CATEGORIES = new Set<string>(Object.keys(PROVIDER_CATEGORIES));

const LOCAL_HTTP_HOSTS = new Set(["localhost", "127.0.0.1"]);

export function findDuplicateNames(presets: readonly PresetLike[]): string[] {
  const firstIndexByName = new Map<string, number>();
  const violations: string[] = [];
  presets.forEach((preset, index) => {
    const first = firstIndexByName.get(preset.name);
    if (first === undefined) {
      firstIndexByName.set(preset.name, index);
    } else {
      violations.push(
        `duplicate preset name "${preset.name}" at indexes ${first} and ${index}`,
      );
    }
  });
  return violations;
}

function urlViolation(
  presetName: string,
  field: string,
  value: unknown,
): string | undefined {
  if (typeof value !== "string") {
    return `"${presetName}": ${field} is not a string`;
  }
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return `"${presetName}": ${field} "${value}" is not a valid URL`;
  }
  if (url.protocol === "https:") return undefined;
  if (url.protocol === "http:" && LOCAL_HTTP_HOSTS.has(url.hostname)) {
    return undefined;
  }
  return `"${presetName}": ${field} "${value}" must use https (http only for localhost/127.0.0.1)`;
}

export function findUrlViolations(presets: readonly PresetLike[]): string[] {
  return presets.flatMap((preset) => {
    const checks: Array<[string, unknown]> = [];
    // An empty link means "no page" (Gemini's "自定义" custom template has
    // websiteUrl: ""), so only links that are present must be valid.
    if (preset.websiteUrl !== undefined && preset.websiteUrl !== "") {
      checks.push(["websiteUrl", preset.websiteUrl]);
    }
    if (preset.apiKeyUrl !== undefined && preset.apiKeyUrl !== "") {
      checks.push(["apiKeyUrl", preset.apiKeyUrl]);
    }
    (preset.endpointCandidates ?? []).forEach((candidate, index) => {
      checks.push([`endpointCandidates[${index}]`, candidate]);
    });
    return checks
      .map(([field, value]) => urlViolation(preset.name, field, value))
      .filter((violation): violation is string => violation !== undefined);
  });
}

export function findInvalidCodexToml(
  presets: readonly { name: string; config: string }[],
): string[] {
  return presets.flatMap((preset) => {
    try {
      parseToml(preset.config);
      return [];
    } catch (error) {
      const reason = error instanceof Error ? error.message : String(error);
      return [`"${preset.name}": config is not valid TOML: ${reason}`];
    }
  });
}

const PLACEHOLDER_PATTERN = /\$\{([^}]*)\}/g;

function collectStrings(value: unknown, out: string[] = []): string[] {
  if (typeof value === "string") {
    out.push(value);
  } else if (Array.isArray(value)) {
    value.forEach((item) => collectStrings(item, out));
  } else if (value && typeof value === "object") {
    Object.values(value).forEach((item) => collectStrings(item, out));
  }
  return out;
}

export function findUnresolvedPlaceholders(
  presets: readonly PresetLike[],
  templatedContent: (preset: PresetLike) => unknown,
): string[] {
  return presets.flatMap((preset) => {
    const declared = new Set(Object.keys(preset.templateValues ?? {}));
    const missing = new Set<string>();
    for (const text of collectStrings(templatedContent(preset))) {
      for (const [, variable] of text.matchAll(PLACEHOLDER_PATTERN)) {
        if (!declared.has(variable)) missing.add(variable);
      }
    }
    return [...missing].map(
      (variable) =>
        `"${preset.name}": placeholder \${${variable}} has no templateValues entry`,
    );
  });
}

export function findUnknownCategories(
  presets: readonly PresetLike[],
): string[] {
  return presets
    .filter(
      (preset) =>
        preset.category !== undefined && !KNOWN_CATEGORIES.has(preset.category),
    )
    .map(
      (preset) =>
        `"${preset.name}": unknown category "${preset.category}" (expected one of ${[...KNOWN_CATEGORIES].join(", ")})`,
    );
}

interface OpenClawPresetLike {
  name: string;
  settingsConfig: { models?: Array<{ id: string }> };
  suggestedDefaults?: { model?: { primary: string } };
}

/**
 * Model id behind an OpenClaw "<provider-key>/<model-id>" ref. The add form
 * replaces everything up to the first "/" with the real provider key
 * (rebaseOpenClawModelRef), so only the remainder must name a preset model.
 */
function openClawRefModelId(modelRef: string): string {
  const slashIndex = modelRef.indexOf("/");
  return slashIndex === -1 ? modelRef : modelRef.slice(slashIndex + 1);
}

export function findUnresolvedOpenClawPrimaryModels(
  presets: readonly OpenClawPresetLike[],
): string[] {
  return presets.flatMap((preset) => {
    const primary = preset.suggestedDefaults?.model?.primary;
    if (!primary) return [];
    const modelId = openClawRefModelId(primary);
    const modelIds = (preset.settingsConfig.models ?? []).map(
      (model) => model.id,
    );
    return modelIds.includes(modelId)
      ? []
      : [
          `"${preset.name}": suggestedDefaults.model.primary "${primary}" resolves to model "${modelId}", which is not in settingsConfig.models (${modelIds.join(", ") || "none"})`,
        ];
  });
}

export function findHiddenClaudePresets(
  presets: readonly PresetLike[],
): string[] {
  return presets
    .filter((preset) => preset.hidden === true)
    .map(
      (preset) =>
        `"${preset.name}" sets hidden: true, but Claude preset ids are index-coupled: ` +
        "ProviderForm numbers them `claude-${index}` after `.filter((p) => !p.hidden)`, " +
        "while useProviderCategory and AddProviderDialog decode that index into the " +
        "unfiltered providerPresets array, so every later preset would pick up the " +
        "wrong category, endpoint candidates and official seed. Fix that coupling " +
        "before hiding a preset.",
    );
}

describe("provider preset invariants", () => {
  it.each(SUITES.map((s) => [s.app, s] as const))(
    "%s has presets",
    (_app, { presets }) => {
      expect(presets.length).toBeGreaterThan(0);
    },
  );

  describe("names are unique per app", () => {
    it.each(SUITES.map((s) => [s.app, s] as const))(
      "%s",
      (_app, { presets }) => {
        expect(findDuplicateNames(presets)).toEqual([]);
      },
    );

    it("reports a duplicate name", () => {
      expect(
        findDuplicateNames([
          { name: "Relay" },
          { name: "Other" },
          { name: "Relay" },
        ]),
      ).toEqual(['duplicate preset name "Relay" at indexes 0 and 2']);
    });
  });

  describe("URLs parse and use https", () => {
    it.each(SUITES.map((s) => [s.app, s] as const))(
      "%s",
      (_app, { presets }) => {
        expect(findUrlViolations(presets)).toEqual([]);
      },
    );

    it("reports http, unparsable and non-string URLs but allows local http", () => {
      expect(
        findUrlViolations([
          { name: "Custom Template", websiteUrl: "", apiKeyUrl: "" },
          {
            name: "Plain Http Endpoint",
            websiteUrl: "https://example.com",
            endpointCandidates: ["http://api.example.com/v1"],
          },
          {
            name: "Bad",
            websiteUrl: "http://example.com",
            apiKeyUrl: "not a url",
            endpointCandidates: [
              "https://ok.example.com",
              "http://localhost:3000/v1",
              "http://127.0.0.1:8080",
              42 as unknown as string,
            ],
          },
        ]),
      ).toEqual([
        '"Plain Http Endpoint": endpointCandidates[0] "http://api.example.com/v1" must use https (http only for localhost/127.0.0.1)',
        '"Bad": websiteUrl "http://example.com" must use https (http only for localhost/127.0.0.1)',
        '"Bad": apiKeyUrl "not a url" is not a valid URL',
        '"Bad": endpointCandidates[3] is not a string',
      ]);
    });
  });

  describe("Codex config is valid TOML", () => {
    it("codex", () => {
      expect(findInvalidCodexToml(codexProviderPresets)).toEqual([]);
    });

    it("reports invalid TOML", () => {
      const violations = findInvalidCodexToml([
        { name: "Good", config: 'model = "gpt-5.5"\n' },
        { name: "Broken", config: 'model = "unterminated\n[model_providers' },
      ]);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toMatch(/^"Broken": config is not valid TOML: /);
    });
  });

  describe("${VAR} placeholders have templateValues entries", () => {
    it.each(SUITES.map((s) => [s.app, s] as const))(
      "%s",
      (_app, { presets, templatedContent }) => {
        expect(findUnresolvedPlaceholders(presets, templatedContent)).toEqual(
          [],
        );
      },
    );

    it("reports a placeholder without a templateValues entry", () => {
      const presets: Array<PresetLike & { settingsConfig: unknown }> = [
        {
          name: "Bedrock",
          settingsConfig: {
            env: {
              ANTHROPIC_BASE_URL: "https://bedrock.${AWS_REGION}.example.com",
              AWS_REGION: "${AWS_REGION}",
              AWS_PROFILE: "${AWS_PROFILE}",
            },
            list: ["${ENDPOINT_ID}"],
          },
          templateValues: { AWS_REGION: {} },
        },
      ];
      expect(
        findUnresolvedPlaceholders(
          presets,
          (preset) => (preset as (typeof presets)[number]).settingsConfig,
        ),
      ).toEqual([
        '"Bedrock": placeholder ${AWS_PROFILE} has no templateValues entry',
        '"Bedrock": placeholder ${ENDPOINT_ID} has no templateValues entry',
      ]);
    });
  });

  describe("categories are known ProviderCategory values", () => {
    it.each(SUITES.map((s) => [s.app, s] as const))(
      "%s",
      (_app, { presets }) => {
        expect(findUnknownCategories(presets)).toEqual([]);
      },
    );

    it("allows a missing category and reports an unknown one", () => {
      const violations = findUnknownCategories([
        { name: "No Category" },
        { name: "Typo", category: "agregator" },
        { name: "Inherited", category: "toString" },
      ]);
      expect(violations).toHaveLength(2);
      expect(violations[0]).toMatch(/^"Typo": unknown category "agregator"/);
      expect(violations[1]).toMatch(/^"Inherited": unknown category/);
    });
  });

  describe("OpenClaw primary model refs name a preset model", () => {
    it("openclaw", () => {
      expect(
        findUnresolvedOpenClawPrimaryModels(openclawProviderPresets),
      ).toEqual([]);
    });

    it("strips only the provider key and reports a missing model", () => {
      expect(
        findUnresolvedOpenClawPrimaryModels([
          {
            name: "Nested Id",
            settingsConfig: { models: [{ id: "openai/gpt-5.5" }] },
            suggestedDefaults: { model: { primary: "relay/openai/gpt-5.5" } },
          },
          {
            name: "No Defaults",
            settingsConfig: { models: [] },
          },
          {
            name: "Missing",
            settingsConfig: { models: [{ id: "glm-4.6" }] },
            suggestedDefaults: { model: { primary: "zhipu/glm-4.5" } },
          },
        ]),
      ).toEqual([
        '"Missing": suggestedDefaults.model.primary "zhipu/glm-4.5" resolves to model "glm-4.5", which is not in settingsConfig.models (glm-4.6)',
      ]);
    });
  });

  describe("no Claude preset is hidden", () => {
    it("claude", () => {
      expect(findHiddenClaudePresets(providerPresets)).toEqual([]);
    });

    it("explains the id-index coupling when a preset is hidden", () => {
      const violations = findHiddenClaudePresets([
        { name: "Visible" },
        { name: "Retired", hidden: true },
      ]);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toMatch(/^"Retired" sets hidden: true/);
      expect(violations[0]).toContain("useProviderCategory");
      expect(violations[0]).toContain("AddProviderDialog");
    });
  });
});
