import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import {
  buildProviderSearchText,
  getSearchableEndpoints,
  getSearchableModels,
} from "@/utils/providerSearch";

const provider = (
  settingsConfig: unknown,
  overrides: Partial<Provider> = {},
): Provider => ({
  id: "p",
  name: "Provider",
  settingsConfig: settingsConfig as Provider["settingsConfig"],
  ...overrides,
});

describe("getSearchableModels", () => {
  const cases: Array<{
    name: string;
    appId: AppId;
    provider: Provider;
    expected: string[];
  }> = [
    {
      name: "claude env model keys",
      appId: "claude",
      provider: provider({
        env: {
          ANTHROPIC_MODEL: "kimi-k2",
          ANTHROPIC_SMALL_FAST_MODEL: "legacy-small",
          ANTHROPIC_DEFAULT_HAIKU_MODEL: "glm-4.5-air",
          ANTHROPIC_DEFAULT_SONNET_MODEL: "glm-4.6",
          ANTHROPIC_DEFAULT_OPUS_MODEL: "glm-4.6[1m]",
          ANTHROPIC_DEFAULT_FABLE_MODEL: "fable-x",
          ANTHROPIC_BASE_URL: "https://open.bigmodel.cn/api/anthropic",
        },
      }),
      expected: [
        "kimi-k2",
        "legacy-small",
        "glm-4.5-air",
        "glm-4.6",
        "glm-4.6[1m]",
        "fable-x",
      ],
    },
    {
      name: "claude skips non-string and blank values",
      appId: "claude",
      provider: provider({
        env: { ANTHROPIC_MODEL: 42, ANTHROPIC_DEFAULT_SONNET_MODEL: "  " },
      }),
      expected: [],
    },
    {
      name: "claude-desktop env and model routes",
      appId: "claude-desktop",
      provider: provider(
        { env: { ANTHROPIC_MODEL: "deepseek-chat" } },
        {
          meta: {
            claudeDesktopModelRoutes: {
              "claude-sonnet-5": { model: "glm-4.6" },
              "claude-haiku-4-5": { model: "" },
            },
          },
        },
      ),
      expected: ["deepseek-chat", "glm-4.6"],
    },
    {
      name: "codex top-level TOML model",
      appId: "codex",
      provider: provider({
        auth: {},
        config:
          'model_provider = "zhipu"\nmodel = "glm-4.6"\n\n[model_providers.zhipu]\nname = "zhipu"\nmodel = "ignored-nested"\n',
      }),
      expected: ["glm-4.6"],
    },
    {
      name: "codex config without a model",
      appId: "codex",
      provider: provider({ config: 'model_provider = "x"\n' }),
      expected: [],
    },
    {
      name: "codex broken TOML",
      appId: "codex",
      provider: provider({ config: 'model = "unterminated\n[[[' }),
      expected: [],
    },
    {
      name: "codex non-string config",
      appId: "codex",
      provider: provider({ config: { model: "glm-4.6" } }),
      expected: [],
    },
    {
      name: "gemini env GEMINI_MODEL",
      appId: "gemini",
      provider: provider({ env: { GEMINI_MODEL: "gemini-3.5-flash" } }),
      expected: ["gemini-3.5-flash"],
    },
    {
      name: "opencode model map keys and names",
      appId: "opencode",
      provider: provider({
        npm: "@ai-sdk/openai-compatible",
        options: { baseURL: "https://api.example.com/v1" },
        models: {
          "glm-4.6": { name: "GLM 4.6" },
          "kimi-k2": {},
          broken: null,
        },
      }),
      expected: ["glm-4.6", "GLM 4.6", "kimi-k2", "broken"],
    },
    {
      name: "openclaw model list ids and names",
      appId: "openclaw",
      provider: provider({
        baseUrl: "https://api.example.com/v1",
        models: [
          { id: "glm-4.6", name: "GLM-4.6" },
          { id: "deepseek-v3" },
          "not-an-object",
          null,
        ],
      }),
      expected: ["glm-4.6", "GLM-4.6", "deepseek-v3"],
    },
    {
      name: "hermes model list ids and names",
      appId: "hermes",
      provider: provider({
        name: "relay",
        base_url: "https://api.example.com/v1",
        models: [{ id: "anthropic/claude-opus-4-8", name: "Opus" }],
      }),
      expected: ["anthropic/claude-opus-4-8", "Opus"],
    },
    {
      name: "hermes model dict form",
      appId: "hermes",
      provider: provider({
        models: { "openai/gpt-5.5": { context_length: 200000 } },
      }),
      expected: ["openai/gpt-5.5"],
    },
    {
      name: "openclaw with models of the wrong type",
      appId: "openclaw",
      provider: provider({ models: "glm-4.6" }),
      expected: [],
    },
    {
      name: "grokbuild is not indexed",
      appId: "grokbuild",
      provider: provider({ config: '[models]\ndefault = "grok-4"\n' }),
      expected: [],
    },
  ];

  it.each(cases)("$name", ({ appId, provider, expected }) => {
    expect(getSearchableModels(appId, provider)).toEqual(expected);
  });

  it.each([null, undefined, "settings", 42, ["glm-4.6"]])(
    "returns no models for a non-object settingsConfig (%s)",
    (settingsConfig) => {
      for (const appId of [
        "claude",
        "claude-desktop",
        "codex",
        "gemini",
        "opencode",
        "openclaw",
        "hermes",
      ] as AppId[]) {
        expect(getSearchableModels(appId, provider(settingsConfig))).toEqual(
          [],
        );
      }
    },
  );
});

describe("getSearchableEndpoints", () => {
  it("collects every endpoint field the provider cards display", () => {
    expect(
      getSearchableEndpoints(
        provider({
          env: {
            ANTHROPIC_BASE_URL: "https://anthropic.example.com",
            GOOGLE_GEMINI_BASE_URL: "https://gemini.example.com",
          },
          baseUrl: "https://openclaw.example.com",
          base_url: "https://hermes.example.com",
          options: { baseURL: "https://opencode.example.com" },
          config:
            'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://codex.example.com/v1"\n',
        }),
      ),
    ).toEqual([
      "https://anthropic.example.com",
      "https://gemini.example.com",
      "https://openclaw.example.com",
      "https://hermes.example.com",
      "https://opencode.example.com",
      "https://codex.example.com/v1",
    ]);
  });

  it("returns nothing for malformed configs", () => {
    expect(getSearchableEndpoints(provider(null))).toEqual([]);
    expect(getSearchableEndpoints(provider("text"))).toEqual([]);
    expect(
      getSearchableEndpoints(provider({ env: "x", options: [], config: 1 })),
    ).toEqual([]);
  });
});

describe("buildProviderSearchText", () => {
  it("lower-cases name, notes, website, endpoints and models", () => {
    const text = buildProviderSearchText(
      "claude",
      provider(
        {
          env: {
            ANTHROPIC_BASE_URL: "https://Relay.Example.com",
            ANTHROPIC_DEFAULT_SONNET_MODEL: "GLM-4.6",
          },
        },
        {
          name: "Zhipu Relay",
          notes: "Team KEY",
          websiteUrl: "https://BigModel.cn",
        },
      ),
    );

    expect(text).toBe(
      [
        "zhipu relay",
        "team key",
        "https://bigmodel.cn",
        "https://relay.example.com",
        "glm-4.6",
      ].join("\n"),
    );
  });

  it("does not match a keyword across two fields", () => {
    const text = buildProviderSearchText(
      "gemini",
      provider({ env: { GEMINI_MODEL: "flash" } }, { name: "Gemini" }),
    );
    expect(text.includes("gemini flash")).toBe(false);
    expect(text.includes("geminiflash")).toBe(false);
    expect(text.includes("flash")).toBe(true);
  });

  it("never throws on malformed provider data", () => {
    const malformed = [
      provider(undefined),
      provider({ env: null, models: 5, config: "[[[" }),
      provider({ models: [undefined, 1, { id: 2 }] }),
      provider({}, { meta: { claudeDesktopModelRoutes: null as never } }),
    ];
    for (const appId of [
      "claude",
      "claude-desktop",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
    ] as AppId[]) {
      for (const item of malformed) {
        expect(buildProviderSearchText(appId, item)).toBe("provider");
      }
    }
  });
});
