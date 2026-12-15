import { describe, expect, it } from "vitest";
import { detectBalanceProvider } from "./balanceProviders";

describe("detectBalanceProvider (CCS-041)", () => {
  it("matches vendor hosts and their subdomains", () => {
    expect(detectBalanceProvider("https://api.deepseek.com/anthropic")).toBe(
      true,
    );
    expect(detectBalanceProvider("https://API.STEPFUN.AI/v1")).toBe(true);
    expect(detectBalanceProvider("https://openrouter.ai/api/v1")).toBe(true);
  });

  it("ignores vendors named in the path, query, userinfo or a look-alike host", () => {
    for (const url of [
      "https://relay.example.com/openrouter.ai/api/v1",
      "https://api.deepseek.com.evil.example",
      "https://relay.example.com/v1?api.deepseek.com",
      "https://api.deepseek.com@evil.example/v1",
      "https://evilopenrouter.ai/api/v1",
      "",
    ]) {
      expect(detectBalanceProvider(url)).toBe(false);
    }
  });
});
