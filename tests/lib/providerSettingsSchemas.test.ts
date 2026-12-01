import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MockInstance } from "vitest";
import {
  checkProviderSettings,
  checkProvidersSettings,
  providerSettingsSchemas,
  settingsSchemaFor,
  resetReportedSettingsIssues,
} from "@/lib/schemas/providerSettings";
import type { AppId } from "@/lib/api/types";
import type { Provider } from "@/types";
import type { ProviderSettingsByApp } from "@/types/providerSettings";

const VALID: { [A in keyof ProviderSettingsByApp]: ProviderSettingsByApp[A] } =
  {
    claude: {
      env: {
        ANTHROPIC_BASE_URL: "https://api.example.com",
        ANTHROPIC_AUTH_TOKEN: "sk-x",
      },
      model: "claude-sonnet",
    },
    codex: {
      auth: { OPENAI_API_KEY: "sk-x" },
      config: 'model_provider = "x"\n',
    },
    gemini: {
      env: { GEMINI_API_KEY: "k", GOOGLE_GEMINI_BASE_URL: "https://g" },
      config: { mcpServers: {} },
    },
    grokbuild: { config: 'model = "grok"\n' },
    opencode: {
      npm: "@ai-sdk/openai-compatible",
      name: "Example",
      options: { baseURL: "https://api.example.com/v1", apiKey: "sk-x" },
      models: {
        "gpt-4o": { name: "GPT-4o", limit: { context: 128000, output: 4096 } },
      },
    },
    openclaw: {
      baseUrl: "https://api.example.com/v1",
      apiKey: "sk-x",
      api: "openai-completions",
      models: [
        {
          id: "m1",
          name: "Model 1",
          reasoning: true,
          input: ["text", "image"],
          cost: { input: 1, output: 2, cacheRead: 0.1 },
          contextWindow: 200000,
          compat: { maxTokensField: "max_tokens" },
        },
      ],
      headers: { "X-Test": "1" },
      authHeader: false,
    },
    hermes: {
      name: "example",
      base_url: "https://api.example.com/v1",
      api_key: "sk-x",
      api_mode: "chat_completions",
      models: [{ id: "m1", context_length: 32000 }],
      rate_limit_delay: 1.5,
    },
  };

const APPS = Object.keys(VALID) as (keyof typeof VALID)[];

describe("provider settings schemas (REF-24)", () => {
  let warn: MockInstance<typeof console.warn>;

  beforeEach(() => {
    resetReportedSettingsIssues();
    warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  });
  afterEach(() => {
    warn.mockRestore();
  });

  it.each(APPS)("accepts a valid %s settingsConfig", (app) => {
    expect(providerSettingsSchemas[app].safeParse(VALID[app]).success).toBe(
      true,
    );
    expect(checkProviderSettings(app, VALID[app])).toBe(true);
    expect(warn).not.toHaveBeenCalled();
  });

  it.each(APPS)("accepts an empty-ish %s settingsConfig", (app) => {
    // Every field is optional except the ones Rust requires.
    const minimal: Record<string, unknown> =
      app === "opencode"
        ? { npm: "@ai-sdk/anthropic" }
        : app === "hermes"
          ? { name: "h" }
          : {};
    expect(checkProviderSettings(app, minimal)).toBe(true);
  });

  it.each(APPS)("keeps unknown keys for %s (passthrough)", (app) => {
    const value = {
      ...VALID[app],
      futureField: { nested: [1, 2, 3] },
    };
    const result = providerSettingsSchemas[app].safeParse(value);
    expect(result.success).toBe(true);
    expect(result.data).toMatchObject({ futureField: { nested: [1, 2, 3] } });
  });

  it("keeps unknown keys inside nested objects", () => {
    const result = providerSettingsSchemas.openclaw.safeParse({
      models: [{ id: "m", extra: true, cost: { input: 1, output: 2, x: 3 } }],
    });
    expect(result.success).toBe(true);
    expect(result.data?.models?.[0]).toMatchObject({
      extra: true,
      cost: { x: 3 },
    });
  });

  it.each<[AppId, unknown]>([
    ["claude", { env: { ANTHROPIC_BASE_URL: 42 } }],
    ["codex", { config: { not: "a string" } }],
    ["gemini", { env: "nope" }],
    ["grokbuild", { config: 1 }],
    ["opencode", { options: {} }],
    ["openclaw", { models: [{ name: "missing id" }] }],
    ["hermes", { name: "h", api_mode: "unknown_mode" }],
    ["claude", null],
    ["claude", ["not", "an", "object"]],
  ])("warns for an invalid %s shape and leaves the value as is", (app, raw) => {
    const snapshot = JSON.stringify(raw);
    expect(checkProviderSettings(app, raw, { providerId: "p1" })).toBe(false);
    expect(warn).toHaveBeenCalledTimes(1);
    expect(String(warn.mock.calls[0][0])).toContain(app);
    expect(String(warn.mock.calls[0][0])).toContain('"p1"');
    expect(JSON.stringify(raw)).toBe(snapshot);
  });

  it("uses a generic object schema for OMO entries and apps without a type", () => {
    const omo = { agents: { sisyphus: { model: "x" } } };
    expect(checkProviderSettings("opencode", omo, { category: "omo" })).toBe(
      true,
    );
    expect(
      checkProviderSettings("opencode", omo, { category: "omo-slim" }),
    ).toBe(true);
    expect(checkProviderSettings("opencode", omo)).toBe(false);
    expect(
      settingsSchemaFor("claude-desktop").safeParse({ any: 1 }).success,
    ).toBe(true);
    expect(checkProviderSettings("claude-desktop", { env: { A: 1 } })).toBe(
      true,
    );
    expect(checkProviderSettings("claude-desktop", "string")).toBe(false);
  });

  it("returns the provider map unchanged, keeping invalid raw values", () => {
    const invalidSettings = { env: { ANTHROPIC_BASE_URL: 42 }, extra: "x" };
    const providers: Record<string, Provider> = {
      good: {
        id: "good",
        name: "Good",
        settingsConfig: VALID.claude,
      },
      bad: { id: "bad", name: "Bad", settingsConfig: invalidSettings },
    };
    const result = checkProvidersSettings("claude", providers);
    expect(result).toBe(providers);
    expect(result.bad.settingsConfig).toBe(invalidSettings);
    expect(result.bad.settingsConfig).toEqual({
      env: { ANTHROPIC_BASE_URL: 42 },
      extra: "x",
    });
    expect(warn).toHaveBeenCalledTimes(1);
    expect(String(warn.mock.calls[0][0])).toContain('"bad"');
  });

  it("reports the same problem only once per session", () => {
    const bad = { env: "not-an-object" };
    checkProviderSettings("claude", bad, { providerId: "p1" });
    checkProviderSettings("claude", bad, { providerId: "p1" });
    expect(warn).toHaveBeenCalledTimes(1);
    checkProviderSettings("claude", bad, { providerId: "p2" });
    expect(warn).toHaveBeenCalledTimes(2);
  });
});
