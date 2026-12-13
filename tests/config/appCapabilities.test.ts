import { describe, expect, it } from "vitest";
import { APP_CAPABILITIES, APP_IDS, isAppId } from "@/config/appConfig";

describe("APP_CAPABILITIES", () => {
  it("has exactly one entry per app id", () => {
    expect(Object.keys(APP_CAPABILITIES).sort()).toEqual([...APP_IDS].sort());
  });

  it("marks OpenCode, OpenClaw and Hermes as additive", () => {
    const additive = APP_IDS.filter((id) => APP_CAPABILITIES[id].additive);
    expect(additive).toEqual(["opencode", "openclaw", "hermes"]);
  });

  it("every app supports sessions", () => {
    for (const id of APP_IDS) {
      expect(APP_CAPABILITIES[id].sessions).toBe(true);
    }
  });

  it("only OpenClaw lacks skills and MCP", () => {
    expect(APP_IDS.filter((id) => !APP_CAPABILITIES[id].skills)).toEqual([
      "openclaw",
    ]);
    expect(APP_IDS.filter((id) => !APP_CAPABILITIES[id].mcp)).toEqual([
      "openclaw",
    ]);
  });

  it("maps Claude Desktop's shared features to Claude and others to themselves", () => {
    expect(APP_CAPABILITIES["claude-desktop"].sharedFeatureApp).toBe("claude");
    for (const id of APP_IDS.filter((id) => id !== "claude-desktop")) {
      expect(APP_CAPABILITIES[id].sharedFeatureApp).toBe(id);
    }
  });

  it("offers proxy takeover and failover only for non-additive apps other than Claude Desktop", () => {
    const proxyApps = APP_IDS.filter(
      (id) => APP_CAPABILITIES[id].proxyTakeover,
    );
    expect(proxyApps).toEqual(["claude", "codex", "gemini", "grokbuild"]);
    expect(APP_IDS.filter((id) => APP_CAPABILITIES[id].failover)).toEqual(
      proxyApps,
    );
    expect(
      APP_IDS.filter((id) => APP_CAPABILITIES[id].claudeDesktopRoute),
    ).toEqual(["claude-desktop"]);
  });

  it("keeps app-specific provider actions where they were", () => {
    expect(APP_IDS.filter((id) => APP_CAPABILITIES[id].omo)).toEqual([
      "opencode",
    ]);
    expect(APP_IDS.filter((id) => APP_CAPABILITIES[id].openTerminal)).toEqual([
      "claude",
    ]);
    expect(APP_CAPABILITIES.openclaw.setAsDefault).toBe("defaultModel");
    expect(APP_CAPABILITIES.hermes.setAsDefault).toBe("switch");
    expect(
      APP_IDS.filter((id) => APP_CAPABILITIES[id].setAsDefault !== null),
    ).toEqual(["openclaw", "hermes"]);
    expect(APP_IDS.filter((id) => APP_CAPABILITIES[id].healthBanner)).toEqual([
      "openclaw",
    ]);
  });

  it("uses dedicated toolbars only for OpenClaw and Hermes", () => {
    expect(APP_CAPABILITIES.openclaw.toolbar).toBe("openclaw");
    expect(APP_CAPABILITIES.hermes.toolbar).toBe("hermes");
    for (const id of APP_IDS.filter(
      (id) => id !== "openclaw" && id !== "hermes",
    )) {
      expect(APP_CAPABILITIES[id].toolbar).toBe("default");
    }
  });
});

describe("isAppId", () => {
  it("accepts known ids only", () => {
    expect(isAppId("codex")).toBe(true);
    expect(isAppId("claude-desktop")).toBe(true);
    expect(isAppId("nope")).toBe(false);
    expect(isAppId(null)).toBe(false);
  });
});
