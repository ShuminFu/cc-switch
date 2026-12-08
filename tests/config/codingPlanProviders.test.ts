import { describe, expect, it } from "vitest";
import {
  CODING_PLAN_PROVIDERS,
  detectCodingPlanProvider,
  hostMatches,
  parseBaseUrl,
} from "@/config/codingPlanProviders";
import { listPresetUrls } from "./sourceFiles";

/** The substring regexes used before host-based detection (first match wins). */
const LEGACY_PATTERNS: ReadonlyArray<[string, RegExp]> = [
  ["kimi", /api\.kimi\.com\/coding/i],
  ["zhipu", /bigmodel\.cn|api\.z\.ai/i],
  ["zhipu_team", /bigmodel\.cn/i],
  ["minimax", /api\.minimaxi?\.com|api\.minimax\.io/i],
  ["zenmux", /zenmux\./i],
  ["volcengine", /volces\.com\/api\/coding/i],
];

function legacyDetect(url: string): string | null {
  return LEGACY_PATTERNS.find(([, pattern]) => pattern.test(url))?.[0] ?? null;
}

describe("detectCodingPlanProvider", () => {
  it("resolves every built-in preset base URL to the expected provider", () => {
    const cases: Array<[string, string]> = [
      ["https://api.kimi.com/coding/", "kimi"],
      ["https://api.kimi.com/coding/v1", "kimi"],
      ["https://open.bigmodel.cn", "zhipu"],
      ["https://open.bigmodel.cn/api/anthropic", "zhipu"],
      ["https://open.bigmodel.cn/api/coding/paas/v4", "zhipu"],
      ["https://api.z.ai/api/anthropic", "zhipu"],
      ["https://api.z.ai/api/coding/paas/v4", "zhipu"],
      ["https://api.minimaxi.com/anthropic", "minimax"],
      ["https://api.minimaxi.com/v1", "minimax"],
      ["https://api.minimax.io/anthropic", "minimax"],
      ["https://api.minimax.io/v1", "minimax"],
      ["https://ark.cn-beijing.volces.com/api/coding", "volcengine"],
      ["https://ark.cn-beijing.volces.com/api/coding/v3", "volcengine"],
      ["HTTPS://OPEN.BIGMODEL.CN/api/anthropic", "zhipu"],
    ];
    for (const [url, expected] of cases) {
      expect(detectCodingPlanProvider(url), url).toBe(expected);
    }
    for (const url of [
      "https://api.kimi.com/v1",
      "https://ark.cn-beijing.volces.com/api/v3",
      "https://ark.cn-beijing.volces.com/api/compatible",
    ]) {
      expect(detectCodingPlanProvider(url), url).toBeNull();
    }
  });

  it("agrees with the legacy substring rules on every URL in the preset modules", () => {
    const urls = listPresetUrls();
    // Sanity check that the scan found the preset modules.
    expect(urls.length).toBeGreaterThan(50);
    expect(
      urls.filter((url) => legacyDetect(url) !== null).length,
    ).toBeGreaterThan(5);
    for (const url of urls) {
      expect(detectCodingPlanProvider(url), url).toBe(legacyDetect(url));
    }
  });

  it("returns null for relay URLs that only embed a vendor host in the path, query or userinfo", () => {
    for (const url of [
      "https://gw.example.com/bigmodel.cn/anthropic",
      "https://relay.example.com/open.bigmodel.cn/api/anthropic",
      "https://relay.example.com/api.kimi.com/coding/v1",
      "https://relay.example.com/v1?upstream=api.z.ai",
      "https://relay.example.com/api.minimaxi.com/anthropic",
      "https://relay.example.com/x?u=https://api.minimax.io/v1",
      "https://relay.example.com/volces.com/api/coding",
      "https://relay.example.com/#open.bigmodel.cn",
      "https://open.bigmodel.cn@relay.example.com/api/anthropic",
      "https://evilbigmodel.cn/api/anthropic",
      "https://open.bigmodel.cn.evil.com/api/anthropic",
      "https://notapi.z.ai/api/anthropic",
    ]) {
      expect(detectCodingPlanProvider(url), url).toBeNull();
    }
  });

  it("accepts scheme-less base URLs", () => {
    expect(detectCodingPlanProvider("open.bigmodel.cn/api/anthropic")).toBe(
      "zhipu",
    );
    expect(detectCodingPlanProvider("  api.z.ai/api/anthropic ")).toBe("zhipu");
    expect(detectCodingPlanProvider("api.kimi.com/coding/")).toBe("kimi");
    expect(
      detectCodingPlanProvider("ark.cn-beijing.volces.com/api/coding/v3"),
    ).toBe("volcengine");
  });

  it("keeps ZenMux substring-based", () => {
    expect(detectCodingPlanProvider("https://api.zenmux.com/anthropic")).toBe(
      "zenmux",
    );
    expect(detectCodingPlanProvider("https://zenmux.ai/api/v1")).toBe("zenmux");
  });

  it("keeps ZenMux deliberately narrower than the backend for path-style URLs", () => {
    // coding_plan.rs::detect_provider treats these as ZenMux; the frontend keeps
    // `/zenmux\./i` (DATA-14), so path-style / loopback URLs are not auto-detected.
    expect(detectCodingPlanProvider("http://127.0.0.1:8080/zenmux")).toBeNull();
    expect(
      detectCodingPlanProvider("https://gw.example.com/zenmux/v1"),
    ).toBeNull();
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
      expect(() => detectCodingPlanProvider(url)).not.toThrow();
      expect(detectCodingPlanProvider(url)).toBeNull();
    }
  });

  it("matches zhipu_team by host only", () => {
    const team = CODING_PLAN_PROVIDERS.find((cp) => cp.id === "zhipu_team");
    expect(team?.matchesBaseUrl("https://open.bigmodel.cn/api/anthropic")).toBe(
      true,
    );
    expect(team?.matchesBaseUrl("https://gw.example.com/bigmodel.cn/x")).toBe(
      false,
    );
    expect(team?.matchesBaseUrl("https://evilbigmodel.cn/x")).toBe(false);
  });
});

describe("parseBaseUrl / hostMatches", () => {
  it("lowercases host and path and adds https:// when the scheme is missing", () => {
    expect(parseBaseUrl("Open.BigModel.cn/API/Anthropic")).toEqual({
      host: "open.bigmodel.cn",
      path: "/api/anthropic",
    });
    expect(parseBaseUrl("http://127.0.0.1:8080/zenmux")).toEqual({
      host: "127.0.0.1",
      path: "/zenmux",
    });
    expect(parseBaseUrl("not a url")).toBeNull();
    expect(parseBaseUrl(undefined)).toBeNull();
  });

  it("requires a dot boundary for suffix matches", () => {
    expect(hostMatches("bigmodel.cn", "bigmodel.cn")).toBe(true);
    expect(hostMatches("open.bigmodel.cn", "bigmodel.cn")).toBe(true);
    expect(hostMatches("evilbigmodel.cn", "bigmodel.cn")).toBe(false);
    expect(hostMatches("bigmodel.cn.evil.com", "bigmodel.cn")).toBe(false);
  });
});
