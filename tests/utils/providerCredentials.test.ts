import { describe, expect, it } from "vitest";
import {
  extractProviderCredentials,
  isOfficialProvider,
} from "@/utils/providerCredentials";
import { getIn, getObject, getString } from "@/utils/objectPath";

describe("objectPath helpers (CCS-214)", () => {
  it("reads nested values safely", () => {
    const value = { a: { b: { c: "x" } }, list: [1] };
    expect(getIn(value, "a", "b", "c")).toBe("x");
    expect(getIn(value, "a", "missing", "c")).toBeUndefined();
    expect(getIn(value, "list", "0")).toBeUndefined();
    expect(getString(value, "a", "b")).toBeUndefined();
    expect(getObject(value, "a", "b")).toEqual({ c: "x" });
    expect(getObject(null, "a")).toEqual({});
  });
});

describe("extractProviderCredentials (CCS-213)", () => {
  const provider = (settingsConfig: Record<string, unknown>) => ({
    name: "P",
    settingsConfig,
  });

  it("claude falls back through the supported key variables", () => {
    expect(
      extractProviderCredentials(
        provider({
          env: { ANTHROPIC_API_KEY: "k", ANTHROPIC_BASE_URL: "https://a" },
        }),
        "claude",
      ),
    ).toEqual({ apiKey: "k", baseUrl: "https://a" });
  });

  it("codex uses OPENAI_API_KEY and the TOML base_url", () => {
    const creds = extractProviderCredentials(
      provider({
        auth: { OPENAI_API_KEY: "sk" },
        config:
          'model_provider = "custom"\n[model_providers.custom]\nbase_url = "https://c/v1"\n',
      }),
      "codex",
    );
    expect(creds).toEqual({ apiKey: "sk", baseUrl: "https://c/v1" });
  });

  it("reads the flat / nested shapes of other apps", () => {
    expect(
      extractProviderCredentials(
        provider({ api_key: "h", base_url: "https://h" }),
        "hermes",
      ),
    ).toEqual({ apiKey: "h", baseUrl: "https://h" });
    expect(
      extractProviderCredentials(
        provider({ apiKey: "o", baseUrl: "https://o" }),
        "openclaw",
      ),
    ).toEqual({ apiKey: "o", baseUrl: "https://o" });
    expect(
      extractProviderCredentials(
        provider({ options: { apiKey: "x", baseURL: "https://x" } }),
        "opencode",
      ),
    ).toEqual({ apiKey: "x", baseUrl: "https://x" });
    expect(
      extractProviderCredentials(
        provider({
          env: { GOOGLE_API_KEY: "g", GOOGLE_GEMINI_BASE_URL: "https://g" },
        }),
        "gemini",
      ),
    ).toEqual({ apiKey: "g", baseUrl: "https://g" });
  });

  it("ignores non-string values", () => {
    expect(
      extractProviderCredentials(
        provider({ env: { ANTHROPIC_AUTH_TOKEN: 42 } }),
        "claude",
      ),
    ).toEqual({ apiKey: undefined, baseUrl: undefined });
  });
});

describe("isOfficialProvider", () => {
  it("detects credential-less official configs per app", () => {
    expect(isOfficialProvider({ settingsConfig: { env: {} } }, "claude")).toBe(
      true,
    );
    expect(
      isOfficialProvider(
        { settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://x" } } },
        "claude",
      ),
    ).toBe(false);
    expect(
      isOfficialProvider({ settingsConfig: { auth: {}, config: "" } }, "codex"),
    ).toBe(true);
    expect(
      isOfficialProvider(
        { settingsConfig: { env: { GEMINI_API_KEY: "k" } } },
        "gemini",
      ),
    ).toBe(false);
    expect(
      isOfficialProvider(
        { settingsConfig: {}, category: "official" },
        "hermes",
      ),
    ).toBe(true);
  });
});
