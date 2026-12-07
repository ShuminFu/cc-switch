import { describe, expect, it } from "vitest";
import {
  BALANCE_PROVIDERS,
  detectBalanceProvider,
} from "@/config/balanceProviders";
import { listPresetUrls } from "./sourceFiles";

/** The substring regexes used before host-based detection (first match wins). */
const LEGACY_PATTERNS: ReadonlyArray<[string, RegExp]> = [
  ["deepseek", /api\.deepseek\.com/i],
  ["stepfun", /api\.stepfun\.(ai|com)/i],
  ["siliconflow", /api\.siliconflow\.(cn|com)/i],
  ["openrouter", /openrouter\.ai/i],
  ["novita", /api\.novita\.ai/i],
];

function legacyDetect(url: string): string | null {
  return LEGACY_PATTERNS.find(([, pattern]) => pattern.test(url))?.[0] ?? null;
}

describe("detectBalanceProvider", () => {
  it("resolves every built-in preset base URL to the expected provider", () => {
    const cases: Array<[string, string]> = [
      ["https://api.deepseek.com", "deepseek"],
      ["https://api.deepseek.com/v1", "deepseek"],
      ["https://api.deepseek.com/anthropic", "deepseek"],
      ["https://api.stepfun.ai/v1", "stepfun"],
      ["https://api.stepfun.ai/step_plan", "stepfun"],
      ["https://api.stepfun.ai/step_plan/v1", "stepfun"],
      ["https://api.stepfun.com/step_plan", "stepfun"],
      ["https://api.stepfun.com/step_plan/v1", "stepfun"],
      ["https://api.siliconflow.cn", "siliconflow"],
      ["https://api.siliconflow.cn/v1", "siliconflow"],
      ["https://api.siliconflow.com", "siliconflow"],
      ["https://api.siliconflow.com/v1", "siliconflow"],
      ["https://openrouter.ai/api", "openrouter"],
      ["https://openrouter.ai/api/v1", "openrouter"],
      ["https://api.novita.ai/anthropic", "novita"],
      ["https://api.novita.ai/openai", "novita"],
      ["https://api.novita.ai/v3/openai", "novita"],
      ["HTTPS://API.DEEPSEEK.COM/v1", "deepseek"],
    ];
    for (const [url, expected] of cases) {
      expect(detectBalanceProvider(url), url).toBe(expected);
    }
  });

  it("agrees with the legacy substring rules on every URL in the preset modules", () => {
    const urls = listPresetUrls();
    expect(urls.length).toBeGreaterThan(50);
    expect(
      urls.filter((url) => legacyDetect(url) !== null).length,
    ).toBeGreaterThan(5);
    for (const url of urls) {
      expect(detectBalanceProvider(url), url).toBe(legacyDetect(url));
    }
  });

  it("returns null for relay URLs that only embed a vendor host in the path, query or userinfo", () => {
    for (const url of [
      "https://relay.example.com/openrouter.ai/v1",
      "https://relay.example.com/api.deepseek.com/v1",
      "https://relay.example.com/v1?upstream=api.stepfun.ai",
      "https://relay.example.com/api.siliconflow.cn/v1",
      "https://relay.example.com/x?u=https://api.novita.ai/openai",
      "https://relay.example.com/#api.siliconflow.com",
      "https://api.deepseek.com@relay.example.com/v1",
      "https://evilopenrouter.ai/api/v1",
      "https://openrouter.ai.evil.com/api/v1",
      "https://api.deepseek.com.relay.example.com/v1",
    ]) {
      expect(detectBalanceProvider(url), url).toBeNull();
    }
  });

  it("accepts scheme-less base URLs", () => {
    expect(detectBalanceProvider("api.deepseek.com/anthropic")).toBe(
      "deepseek",
    );
    expect(detectBalanceProvider(" openrouter.ai/api/v1 ")).toBe("openrouter");
  });

  it("returns null for invalid URL strings without throwing", () => {
    for (const url of [
      "",
      "   ",
      "https://",
      "not a url",
      "http://[::1",
      null,
    ]) {
      expect(() => detectBalanceProvider(url)).not.toThrow();
      expect(detectBalanceProvider(url)).toBeNull();
    }
  });

  it("exposes a per-entry matcher used by the usage script modal", () => {
    const matched = BALANCE_PROVIDERS.filter((bp) =>
      bp.matchesBaseUrl("https://openrouter.ai/api/v1"),
    ).map((bp) => bp.id);
    expect(matched).toEqual(["openrouter"]);
  });
});
