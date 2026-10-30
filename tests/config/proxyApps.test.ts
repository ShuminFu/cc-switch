import { describe, it, expect } from "vitest";
import { PROXY_APP_IDS, getAppLabel, isProxyAppId } from "@/config/appConfig";

// FE-UI-04: every takeover/failover list in the UI is derived from the single
// PROXY_APP_IDS list in appConfig (upstream's equivalent of PR #1's proxyApps).
describe("proxy app list", () => {
  it("lists the four proxy-capable apps", () => {
    expect([...PROXY_APP_IDS]).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
    ]);
    expect(isProxyAppId("grokbuild")).toBe(true);
    expect(isProxyAppId("opencode")).toBe(false);
    expect(isProxyAppId("pi")).toBe(false);
  });

  it("resolves labels from the app config", () => {
    expect(getAppLabel("grokbuild")).toBe("Grok Build");
    expect(getAppLabel("claude")).toBe("Claude");
    expect(getAppLabel("gemini")).toBe("Gemini");
    expect(getAppLabel("unknown-app")).toBe("unknown-app");
  });
});
