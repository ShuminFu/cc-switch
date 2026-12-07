import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import {
  buildProviderSearchText,
  getProviderEndpoint,
  getProviderSearchFields,
} from "@/utils/providerSearch";
import { buildGrokBuildConfig } from "@/utils/grokBuildConfig";

const SECRET = "sk-secret-a1b2c3d4";

function provider(
  settingsConfig: Record<string, any>,
  overrides: Partial<Provider> = {},
): Provider {
  return {
    id: overrides.id ?? "p1",
    name: overrides.name ?? "Relay",
    settingsConfig,
    ...overrides,
  };
}

const CODEX_TOML = [
  'model_provider = "relay"',
  'model = "gpt-5.2-codex"',
  "",
  "[model_providers.relay]",
  'name = "relay"',
  'base_url = "https://codex.relay.example/v1"',
  'wire_api = "responses"',
  `experimental_bearer_token = "${SECRET}"`,
  "",
].join("\n");

const GROK_TOML = buildGrokBuildConfig({
  model: "grok-relay",
  upstreamModel: "grok-4.5-upstream",
  baseUrl: "https://grok.relay.example/v1",
  name: "Grok Relay",
  apiKey: SECRET,
  apiBackend: "responses",
  contextWindow: 500000,
});

/** One realistic provider per app, each carrying the API key `SECRET`. */
const APP_CASES: Array<{
  appId: AppId;
  provider: Provider;
  urls: string[];
  models: string[];
}> = [
  {
    appId: "claude",
    provider: provider({
      env: {
        ANTHROPIC_BASE_URL: "https://claude.relay.example/api",
        ANTHROPIC_AUTH_TOKEN: SECRET,
        ANTHROPIC_API_KEY: SECRET,
        ANTHROPIC_MODEL: "glm-5.2",
        ANTHROPIC_DEFAULT_HAIKU_MODEL: "glm-4.7-air",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "kimi-k3",
        ANTHROPIC_DEFAULT_OPUS_MODEL: "deepseek-v4",
        ANTHROPIC_DEFAULT_FABLE_MODEL: "qwen-fable",
        ANTHROPIC_SMALL_FAST_MODEL: "minimax-m3",
        HTTPS_PROXY: "http://user:pass@proxy.local",
      },
    }),
    urls: ["https://claude.relay.example/api"],
    models: [
      "glm-5.2",
      "glm-4.7-air",
      "kimi-k3",
      "deepseek-v4",
      "qwen-fable",
      "minimax-m3",
    ],
  },
  {
    appId: "claude-desktop",
    provider: provider(
      {
        env: {
          ANTHROPIC_BASE_URL: "https://desktop.relay.example",
          ANTHROPIC_AUTH_TOKEN: SECRET,
          ANTHROPIC_MODEL: "desktop-default-model",
        },
      },
      {
        meta: {
          claudeDesktopModelRoutes: {
            "claude-sonnet-route": { model: "upstream-sonnet-x" },
          },
        },
      },
    ),
    urls: ["https://desktop.relay.example"],
    models: [
      "desktop-default-model",
      "claude-sonnet-route",
      "upstream-sonnet-x",
    ],
  },
  {
    appId: "codex",
    provider: provider({
      auth: { OPENAI_API_KEY: SECRET },
      config: CODEX_TOML,
    }),
    urls: ["https://codex.relay.example/v1"],
    models: ["gpt-5.2-codex"],
  },
  {
    appId: "gemini",
    provider: provider({
      env: {
        GOOGLE_GEMINI_BASE_URL: "https://gemini.relay.example",
        GEMINI_API_KEY: SECRET,
        GEMINI_MODEL: "gemini-3-pro",
      },
    }),
    urls: ["https://gemini.relay.example"],
    models: ["gemini-3-pro"],
  },
  {
    appId: "grokbuild",
    provider: provider({ config: GROK_TOML }),
    urls: ["https://grok.relay.example/v1"],
    models: ["grok-relay", "grok-4.5-upstream"],
  },
  {
    appId: "opencode",
    provider: provider({
      npm: "@ai-sdk/openai-compatible",
      options: {
        baseURL: "https://opencode.relay.example/v1",
        apiKey: SECRET,
        headers: { Authorization: `Bearer ${SECRET}` },
      },
      models: { "qwen3-coder-plus": { name: "Qwen3 Coder" } },
    }),
    urls: ["https://opencode.relay.example/v1"],
    models: ["qwen3-coder-plus"],
  },
  {
    appId: "openclaw",
    provider: provider({
      baseUrl: "https://openclaw.relay.example/v1",
      apiKey: SECRET,
      api: "openai-completions",
      headers: { "X-Api-Key": SECRET },
      models: [{ id: "deepseek-chat", name: "DeepSeek Chat" }],
    }),
    urls: ["https://openclaw.relay.example/v1"],
    models: ["deepseek-chat"],
  },
  {
    appId: "hermes",
    provider: provider({
      name: "relay",
      base_url: "https://hermes.relay.example/v1",
      api_key: SECRET,
      api_mode: "chat_completions",
      models: [{ id: "anthropic/claude-opus-x", context_length: 200000 }],
    }),
    urls: ["https://hermes.relay.example/v1"],
    models: ["anthropic/claude-opus-x"],
  },
];

describe("getProviderSearchFields", () => {
  it.each(APP_CASES)(
    "$appId: includes the endpoint URL and model ids",
    ({ appId, provider, urls, models }) => {
      const fields = getProviderSearchFields(provider, appId);
      for (const value of [...urls, ...models]) {
        expect(fields).toContain(value);
      }
      expect(fields).toContain(provider.name);
    },
  );

  it.each(APP_CASES)(
    "$appId: never exposes api keys or tokens",
    ({ appId, provider }) => {
      const text = buildProviderSearchText(provider, appId);
      expect(text).not.toContain(SECRET.toLowerCase());
      expect(text).not.toContain("a1b2c3d4");
      expect(text).not.toContain("user:pass");
    },
  );

  it("includes name, notes, website and custom endpoint URLs for every app", () => {
    const p = provider(
      {},
      {
        name: "Acme",
        notes: "team relay",
        websiteUrl: "https://acme.example",
        meta: {
          custom_endpoints: {
            "https://backup.acme.example/v1": {
              url: "https://backup.acme.example/v1",
              addedAt: 1,
            },
          },
        },
      },
    );
    for (const { appId } of APP_CASES) {
      expect(getProviderSearchFields(p, appId)).toEqual([
        "Acme",
        "team relay",
        "https://acme.example",
        "https://backup.acme.example/v1",
      ]);
    }
  });

  it("does not read other apps' fields", () => {
    const geminiShape = provider({
      env: { GEMINI_MODEL: "gemini-only-model" },
    });
    expect(getProviderSearchFields(geminiShape, "claude")).not.toContain(
      "gemini-only-model",
    );
  });

  it("does not throw on malformed configs", () => {
    const malformed: unknown[] = [
      null,
      undefined,
      "not an object",
      42,
      [],
      { env: "oops" },
      { env: { ANTHROPIC_BASE_URL: 123, ANTHROPIC_MODEL: { x: 1 } } },
      { config: 7 },
      { config: "[[[ not toml" },
      { options: "x", models: [1, 2] },
      { models: [null, { id: 5 }, "str"] },
      { models: "x", baseUrl: ["a"] },
    ];
    for (const settingsConfig of malformed) {
      for (const { appId } of APP_CASES) {
        const p = {
          id: "bad",
          name: "Bad",
          settingsConfig,
          meta: {
            custom_endpoints: "nope",
            claudeDesktopModelRoutes: { r: null },
          },
        } as unknown as Provider;
        expect(() => getProviderSearchFields(p, appId)).not.toThrow();
        expect(getProviderSearchFields(p, appId)).toContain("Bad");
      }
    }
  });
});

describe("getProviderEndpoint", () => {
  it("returns the Claude / Gemini env base URL or the Codex base_url", () => {
    expect(getProviderEndpoint(APP_CASES[0].provider)).toBe(
      "https://claude.relay.example/api",
    );
    expect(getProviderEndpoint(APP_CASES[2].provider)).toBe(
      "https://codex.relay.example/v1",
    );
    expect(getProviderEndpoint(APP_CASES[3].provider)).toBe(
      "https://gemini.relay.example",
    );
  });

  it("returns undefined when nothing is configured", () => {
    expect(getProviderEndpoint(provider({}))).toBeUndefined();
    expect(
      getProviderEndpoint(provider({ env: { ANTHROPIC_BASE_URL: "  " } })),
    ).toBeUndefined();
    expect(
      getProviderEndpoint({
        id: "x",
        name: "x",
        settingsConfig: null,
      } as unknown as Provider),
    ).toBeUndefined();
  });
});
