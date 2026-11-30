import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TFunction } from "i18next";
import type { Provider, UsageScript } from "@/types";

const testScript = vi.hoisted(() => vi.fn());
vi.mock("@/lib/api", () => ({ usageApi: { testScript } }));
const subscriptionApi = vi.hoisted(() => ({
  getQuota: vi.fn(),
  getBalance: vi.fn(),
  getCodingPlanQuota: vi.fn(),
}));
vi.mock("@/lib/api/subscription", () => ({ subscriptionApi }));

import { extractProviderCredentials } from "@/components/usageScript/extractProviderCredentials";
import { applyTemplateToScript } from "@/components/usageScript/applyTemplate";
import {
  USAGE_TEST_STRATEGIES,
  runUsageTest,
} from "@/components/usageScript/testStrategies";
import { TEMPLATE_TYPES } from "@/config/constants";

const provider = (settingsConfig: Record<string, unknown>): Provider =>
  ({ id: "p1", name: "P", settingsConfig }) as Provider;
const t = ((key: string) => key) as unknown as TFunction;
const script = (extra: Partial<UsageScript> = {}): UsageScript =>
  ({
    enabled: true,
    language: "javascript",
    code: "return {}",
    ...extra,
  }) as UsageScript;

describe("extractProviderCredentials (REF-16)", () => {
  it("reads each app's config shape and trims the trailing slash", () => {
    expect(
      extractProviderCredentials(
        "claude",
        provider({
          env: {
            ANTHROPIC_AUTH_TOKEN: "sk-a",
            ANTHROPIC_BASE_URL: "https://x.dev/",
          },
        }),
      ),
    ).toEqual({ apiKey: "sk-a", baseUrl: "https://x.dev" });
    expect(
      extractProviderCredentials(
        "claude-desktop",
        provider({ env: { ANTHROPIC_API_KEY: "sk-b" } }),
      ).apiKey,
    ).toBe("sk-b");
    expect(
      extractProviderCredentials(
        "codex",
        provider({
          auth: { OPENAI_API_KEY: "sk-c" },
          config: 'model_provider = "x"\nbase_url = "https://c.dev/v1/"\n',
        }),
        // REF-17: the TOML fields come from the backend reader.
        {
          baseUrl: "https://c.dev/v1/",
          goalMode: false,
          remoteCompaction: false,
        },
      ),
    ).toEqual({ apiKey: "sk-c", baseUrl: "https://c.dev/v1" });
    expect(
      extractProviderCredentials("codex", provider({ auth: {}, config: "" }), {
        experimentalBearerToken: "sk-toml",
        goalMode: false,
        remoteCompaction: false,
      }).apiKey,
    ).toBe("sk-toml");
    expect(
      extractProviderCredentials(
        "gemini",
        provider({
          env: { GOOGLE_API_KEY: "g", GOOGLE_GEMINI_BASE_URL: "https://g" },
        }),
      ),
    ).toEqual({ apiKey: "g", baseUrl: "https://g" });
    expect(
      extractProviderCredentials(
        "hermes",
        provider({ api_key: "h", base_url: "https://h/" }),
      ),
    ).toEqual({ apiKey: "h", baseUrl: "https://h" });
    expect(
      extractProviderCredentials(
        "openclaw",
        provider({ apiKey: "o", baseUrl: "https://o" }),
      ),
    ).toEqual({ apiKey: "o", baseUrl: "https://o" });
    expect(
      extractProviderCredentials(
        "opencode",
        provider({ options: { apiKey: "oc", baseURL: "https://oc" } }),
      ),
    ).toEqual({ apiKey: "oc", baseUrl: "https://oc" });
  });

  it("returns empty credentials for missing config", () => {
    expect(
      extractProviderCredentials("claude", { id: "x" } as Provider),
    ).toEqual({ apiKey: undefined, baseUrl: undefined });
  });
});

describe("applyTemplateToScript (REF-16)", () => {
  it("custom clears every credential override", () => {
    const next = applyTemplateToScript(
      script({ apiKey: "k", baseUrl: "u", accessToken: "a", userId: "1" }),
      TEMPLATE_TYPES.CUSTOM,
      "CODE",
      undefined,
    );
    expect(next).toMatchObject({
      code: "CODE",
      apiKey: undefined,
      baseUrl: undefined,
      accessToken: undefined,
      userId: undefined,
    });
  });

  it("token plan keeps ZenMux's own key and auto-detects otherwise", () => {
    const zen = applyTemplateToScript(
      script({ codingPlanProvider: "zenmux", apiKey: "z", baseUrl: "zu" }),
      TEMPLATE_TYPES.TOKEN_PLAN,
      "",
      undefined,
    );
    expect(zen).toMatchObject({ apiKey: "z", baseUrl: "zu", code: "" });
    const detected = applyTemplateToScript(
      script(),
      TEMPLATE_TYPES.TOKEN_PLAN,
      "",
      "https://unknown.example",
    );
    expect(detected.codingPlanProvider).toBe("kimi");
  });
});

describe("usage test strategy map (REF-16)", () => {
  beforeEach(() => vi.clearAllMocks());
  const ctx = (selectedTemplate: string | null) => ({
    t,
    provider: provider({}),
    appId: "claude" as const,
    script: script(),
    selectedTemplate,
    providerCredentials: { apiKey: "k", baseUrl: "https://b" },
  });

  it("has a dedicated strategy per native template", () => {
    expect(Object.keys(USAGE_TEST_STRATEGIES).sort()).toEqual(
      [
        TEMPLATE_TYPES.BALANCE,
        TEMPLATE_TYPES.GITHUB_COPILOT,
        TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION,
        TEMPLATE_TYPES.TOKEN_PLAN,
      ].sort(),
    );
  });

  it("balance: summary + cache update on success", async () => {
    subscriptionApi.getBalance.mockResolvedValue({
      success: true,
      data: [{ planName: "main", remaining: 5, unit: "USD" }],
    });
    const out = await runUsageTest(ctx(TEMPLATE_TYPES.BALANCE));
    expect(subscriptionApi.getBalance).toHaveBeenCalledWith("https://b", "k");
    expect(out.ok).toBe(true);
    if (out.ok) expect(out.cache?.key).toEqual(["usage", "p1", "claude"]);
  });

  it("official subscription: reports the backend error", async () => {
    subscriptionApi.getQuota.mockResolvedValue({
      success: false,
      tiers: [],
      error: "expired",
    });
    expect(
      await runUsageTest(ctx(TEMPLATE_TYPES.OFFICIAL_SUBSCRIPTION)),
    ).toEqual({
      ok: false,
      error: "expired",
    });
  });

  it("falls back to running the user's script", async () => {
    testScript.mockResolvedValue({ success: false, data: [] });
    expect(await runUsageTest(ctx(TEMPLATE_TYPES.GENERAL))).toEqual({
      ok: false,
      error: "endpointTest.noResult",
    });
    expect(testScript).toHaveBeenCalledTimes(1);
  });
});
