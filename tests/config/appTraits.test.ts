import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import { APP_TRAITS, getAppTraits, type AppTraits } from "@/config/appTraits";
import { looksLikeOfficialProvider } from "@/utils/officialProvider";
import { isOfficialSubscriptionProvider } from "@/components/usageScript/usageTemplates";
import { resolveProviderIcon } from "@/utils/providerIcon";
import {
  CODEX_OFFICIAL_PROVIDER_ID,
  supportsOfficialProxyTakeover,
} from "@/utils/providerCapabilities";
import { injectCodingPlanUsageScript } from "@/config/codingPlanProviders";
import type { Provider } from "@/types";
import {
  getApiKeyFromConfig,
  hasApiKeyField,
  setApiKeyInConfig,
} from "@/utils/providerConfig/apiKey";

const ALL_APPS: AppId[] = [
  "claude",
  "claude-desktop",
  "codex",
  "gemini",
  "grokbuild",
  "opencode",
  "openclaw",
  "hermes",
];

/** Apps whose trait `key` equals `value`, sorted. */
const appsWhere = <K extends keyof AppTraits>(key: K, value: AppTraits[K]) =>
  ALL_APPS.filter((app) => getAppTraits(app)[key] === value).sort();

const provider = (settingsConfig: Record<string, unknown>): Provider => ({
  id: "p",
  name: "p",
  settingsConfig,
});

describe("REF-10: per-app traits", () => {
  it("covers every app; unknown ids get neutral defaults", () => {
    expect(Object.keys(APP_TRAITS).sort()).toEqual([...ALL_APPS].sort());
    expect(getAppTraits("unknown-app").universalProviders).toBe(false);
    expect(getAppTraits("unknown-app").codingPlanUsage).toBe(false);
  });

  // Each assertion pins the app list the old `appId === "…"` branch encoded.
  it("matches the app lists of the replaced branches", () => {
    expect(appsWhere("universalProviders", true)).toEqual([
      "claude",
      "codex",
      "gemini",
    ]);
    expect(appsWhere("commonConfigSnippet", true)).toEqual([
      "claude",
      "codex",
      "gemini",
    ]);
    expect(appsWhere("activeProvider", "liveConfig")).toEqual(["opencode"]);
    expect(appsWhere("activeProvider", "defaultModel")).toEqual(["openclaw"]);
    expect(appsWhere("activeProvider", "modelProvider")).toEqual(["hermes"]);
    expect(appsWhere("omoProviders", true)).toEqual(["opencode"]);
    expect(appsWhere("claudeDesktopBridge", true)).toEqual(["claude-desktop"]);
    expect(appsWhere("importSource", "claudeCode")).toEqual(["claude-desktop"]);
    expect(appsWhere("importSource", "liveDefault")).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
    ]);
    expect(appsWhere("routingBadges", "claudeCode")).toEqual(["claude"]);
    expect(appsWhere("routingBadges", "codex")).toEqual(["codex"]);
    expect(appsWhere("configToml", true)).toEqual(["codex"]);
    expect(appsWhere("officialProxyTakeover", true)).toEqual(["codex"]);
    expect(appsWhere("readOnlyEntries", "hermesProvidersDict")).toEqual([
      "hermes",
    ]);
    expect(appsWhere("codingPlanUsage", true)).toEqual(["claude"]);
    expect(appsWhere("envApiKey", "GEMINI_API_KEY")).toEqual(["gemini"]);
    expect(appsWhere("envApiKey", "CODEX_API_KEY")).toEqual(["codex"]);
    expect(appsWhere("officialSeed", "codex")).toEqual(["codex"]);
    expect(appsWhere("officialSeed", "claudeDesktop")).toEqual([
      "claude-desktop",
    ]);
    for (const app of ALL_APPS) {
      expect(getAppTraits(app).liveProviderIds).toBe(
        ["opencode", "openclaw", "hermes"].includes(app) ? app : undefined,
      );
    }
  });

  describe("looksLikeOfficialProvider", () => {
    it("Claude: no ANTHROPIC_BASE_URL", () => {
      expect(looksLikeOfficialProvider("claude", provider({ env: {} }))).toBe(
        true,
      );
      expect(
        looksLikeOfficialProvider(
          "claude",
          provider({ env: { ANTHROPIC_BASE_URL: " " } }),
        ),
      ).toBe(true);
      expect(
        looksLikeOfficialProvider(
          "claude",
          provider({ env: { ANTHROPIC_BASE_URL: "https://x" } }),
        ),
      ).toBe(false);
    });

    it("Codex: no API key and no bearer token", () => {
      expect(looksLikeOfficialProvider("codex", provider({ auth: {} }))).toBe(
        true,
      );
      expect(
        looksLikeOfficialProvider(
          "codex",
          provider({ auth: { OPENAI_API_KEY: "sk" } }),
        ),
      ).toBe(false);
      expect(
        looksLikeOfficialProvider("codex", provider({ auth: {} }), {
          experimentalBearerToken: "t",
        } as never),
      ).toBe(false);
    });

    it("Gemini: no API key and no base URL", () => {
      expect(looksLikeOfficialProvider("gemini", provider({ env: {} }))).toBe(
        true,
      );
      expect(
        looksLikeOfficialProvider(
          "gemini",
          provider({ env: { GOOGLE_GEMINI_BASE_URL: "https://g" } }),
        ),
      ).toBe(false);
    });

    it("never matches apps without an official login", () => {
      for (const app of ["claude-desktop", "opencode", "hermes"] as const) {
        expect(looksLikeOfficialProvider(app, provider({}))).toBe(false);
      }
    });
  });

  it("isOfficialSubscriptionProvider is limited to the detection apps", () => {
    const official = { ...provider({}), category: "official" as const };
    expect(isOfficialSubscriptionProvider(official, "claude")).toBe(true);
    expect(isOfficialSubscriptionProvider(official, "opencode")).toBe(false);
    expect(
      isOfficialSubscriptionProvider(provider({ env: {} }), "gemini"),
    ).toBe(true);
  });

  it("drops the legacy automatic Grok icon only for Grok Build", () => {
    expect(resolveProviderIcon("grokbuild", "grok", "")).toBeUndefined();
    expect(resolveProviderIcon("grokbuild", "grok", "#000")).toBe("grok");
    expect(resolveProviderIcon("claude", "grok", "")).toBe("grok");
  });

  it("official proxy takeover is Codex-only", () => {
    const codexOfficial = {
      id: CODEX_OFFICIAL_PROVIDER_ID,
      category: "official" as const,
    };
    expect(supportsOfficialProxyTakeover("codex", codexOfficial)).toBe(true);
    expect(supportsOfficialProxyTakeover("claude", codexOfficial)).toBe(false);
  });

  it("coding-plan usage scripts are injected for Claude only", () => {
    const p = { settingsConfig: { env: { ANTHROPIC_BASE_URL: "https://x" } } };
    expect(injectCodingPlanUsageScript("codex", p)).toBe(p);
  });
});

describe("API key env field per app", () => {
  it("reads, detects and writes the app's own key variable", () => {
    const config = JSON.stringify({
      env: { GEMINI_API_KEY: "g", CODEX_API_KEY: "c", ANTHROPIC_API_KEY: "a" },
    });
    expect(getApiKeyFromConfig(config, "gemini")).toBe("g");
    expect(getApiKeyFromConfig(config, "codex")).toBe("c");
    expect(getApiKeyFromConfig(config, "claude")).toBe("a");
    expect(getApiKeyFromConfig(config)).toBe("a");
    expect(hasApiKeyField(JSON.stringify({ env: {} }), "gemini")).toBe(false);
    expect(
      JSON.parse(setApiKeyInConfig(config, "new", { appType: "codex" })).env,
    ).toEqual({
      GEMINI_API_KEY: "g",
      CODEX_API_KEY: "new",
      ANTHROPIC_API_KEY: "a",
    });
    const empty = JSON.stringify({ env: {} });
    expect(setApiKeyInConfig(empty, "k", { appType: "gemini" })).toBe(empty);
    expect(
      JSON.parse(
        setApiKeyInConfig(empty, "k", {
          appType: "gemini",
          createIfMissing: true,
        }),
      ).env,
    ).toEqual({ GEMINI_API_KEY: "k" });
  });
});
