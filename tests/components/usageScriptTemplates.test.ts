import { describe, expect, it } from "vitest";
import {
  NATIVE_USAGE_TEMPLATES,
  TEMPLATE_NAME_KEYS,
  detectBalanceProvider,
  generatePresetTemplates,
  getProviderCredentials,
  isOfficialSubscriptionProvider,
} from "@/components/usageScript/templates";
import type { Provider } from "@/types";

const provider = (settingsConfig: Provider["settingsConfig"], extra = {}) =>
  ({ id: "p", name: "P", settingsConfig, ...extra }) as Provider;

describe("usage script templates", () => {
  it("generates a template per type, with names", () => {
    const templates = generatePresetTemplates((k) => `[${k}]`);
    for (const key of Object.keys(TEMPLATE_NAME_KEYS)) {
      expect(templates).toHaveProperty(key);
    }
    expect(NATIVE_USAGE_TEMPLATES.size).toBeGreaterThan(0);
  });

  it("detects balance providers by base URL", () => {
    expect(detectBalanceProvider("https://api.deepseek.com/v1")).toBe(true);
    expect(detectBalanceProvider("https://openrouter.ai/api")).toBe(true);
    expect(detectBalanceProvider("https://example.com")).toBe(false);
    expect(detectBalanceProvider(undefined)).toBe(false);
  });

  it("recognises official subscriptions per app", () => {
    expect(isOfficialSubscriptionProvider(provider({}), "opencode")).toBe(
      false,
    );
    expect(
      isOfficialSubscriptionProvider(
        provider({}, { category: "official" }),
        "claude",
      ),
    ).toBe(true);
    expect(
      isOfficialSubscriptionProvider(provider({ env: {} }), "claude"),
    ).toBe(true);
    expect(
      isOfficialSubscriptionProvider(
        provider({ env: { ANTHROPIC_BASE_URL: "https://x" } }),
        "claude",
      ),
    ).toBe(false);
    expect(
      isOfficialSubscriptionProvider(
        provider({ auth: {}, config: "" }),
        "codex",
      ),
    ).toBe(true);
    expect(
      isOfficialSubscriptionProvider(
        provider({ auth: { OPENAI_API_KEY: "sk" } }),
        "codex",
      ),
    ).toBe(false);
    expect(
      isOfficialSubscriptionProvider(provider({ env: {} }), "gemini"),
    ).toBe(true);
    expect(
      isOfficialSubscriptionProvider(
        provider({ env: { GEMINI_API_KEY: "k" } }),
        "gemini",
      ),
    ).toBe(false);
  });

  it("reads credentials from each app's config shape", () => {
    expect(
      getProviderCredentials(
        provider({
          env: { ANTHROPIC_AUTH_TOKEN: "tok", ANTHROPIC_BASE_URL: "https://a" },
        }),
        "claude",
      ),
    ).toMatchObject({ apiKey: "tok", baseUrl: "https://a" });
    expect(
      getProviderCredentials(
        provider({
          auth: { OPENAI_API_KEY: "sk-codex" },
          config:
            'model_provider = "x"\n[model_providers.x]\nbase_url = "https://c"\n',
        }),
        "codex",
      ).apiKey,
    ).toBe("sk-codex");
    expect(
      getProviderCredentials(
        provider({
          env: { GEMINI_API_KEY: "g", GOOGLE_GEMINI_BASE_URL: "https://g" },
        }),
        "gemini",
      ),
    ).toMatchObject({ apiKey: "g", baseUrl: "https://g" });
    for (const app of [
      "grokbuild",
      "hermes",
      "openclaw",
      "opencode",
    ] as const) {
      const creds = getProviderCredentials(
        provider({
          apiKey: "k",
          baseUrl: "https://b",
          api_key: "k",
          base_url: "https://b",
          options: { apiKey: "k", baseURL: "https://b" },
          env: { XAI_API_KEY: "k" },
        }),
        app,
      );
      expect(creds).toHaveProperty("apiKey");
    }
    expect(
      getProviderCredentials(provider(undefined as never), "claude"),
    ).toEqual(expect.objectContaining({ apiKey: undefined }));
  });
});
