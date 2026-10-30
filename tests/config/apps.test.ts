import { describe, it, expect } from "vitest";
import {
  ALL_APP_IDS,
  APP_REGISTRY,
  appHas,
  appsWith,
  getFirstVisibleApp,
  isAppId,
  isAppVisible,
} from "@/config/apps";
import {
  ADDITIVE_APP_IDS,
  APP_ICON_MAP,
  APP_IDS,
  DEFAULT_VISIBLE_APPS,
  MCP_APP_IDS,
  PROXY_APP_IDS,
  SKILLS_APP_IDS,
} from "@/config/appConfig";

describe("APP_REGISTRY", () => {
  it("lists every app once, in switcher order", () => {
    expect(ALL_APP_IDS).toEqual([
      "claude",
      "claude-desktop",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
      "pi",
    ]);
    expect(APP_IDS).toEqual([...ALL_APP_IDS]);
    expect(Object.keys(DEFAULT_VISIBLE_APPS).sort()).toEqual(
      [...ALL_APP_IDS].sort(),
    );
    for (const id of ALL_APP_IDS) {
      expect(APP_REGISTRY[id].id).toBe(id);
      expect(APP_REGISTRY[id].labelKey).toBe(`apps.${id}`);
      expect(APP_ICON_MAP[id].label).toBe(APP_REGISTRY[id].label);
    }
  });

  it("derives the panel app lists from capabilities", () => {
    expect(SKILLS_APP_IDS).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "hermes",
      "pi",
    ]);
    // Pi has no native MCP registry (upstream #6064).
    expect(appsWith("mcp")).toEqual([...MCP_APP_IDS]);
    expect(MCP_APP_IDS).not.toContain("pi");
    expect(appsWith("additiveLiveConfig")).toEqual([...ADDITIVE_APP_IDS]);
    expect(appsWith("universal")).toEqual(["claude", "codex", "gemini"]);
  });

  it("keeps upstream's typed PROXY_APP_IDS in sync with the registry", () => {
    expect(appsWith("proxy")).toEqual([...PROXY_APP_IDS]);
    expect(appsWith("failover")).toEqual([...PROXY_APP_IDS]);
    expect(appHas("pi", "proxy")).toBe(false);
  });

  it("maps shared-feature and skills target apps", () => {
    expect(APP_REGISTRY["claude-desktop"].featureApp).toBe("claude");
    expect(APP_REGISTRY["claude-desktop"].skillsTargetApp).toBe("claude");
    expect(APP_REGISTRY.openclaw.skillsTargetApp).toBe("claude");
    expect(APP_REGISTRY.codex.featureApp).toBe("codex");
    expect(appHas("claude-desktop", "desktopRoute")).toBe(true);
    expect(appHas("claude", "terminal")).toBe(true);
    expect(appHas("codex", "terminal")).toBe(false);
  });

  it("resolves visibility like upstream (missing keys default to visible)", () => {
    expect(isAppVisible(undefined, "hermes")).toBe(true);
    expect(isAppVisible({ hermes: false }, "hermes")).toBe(false);
    // Settings written before an app existed (e.g. Pi) keep it visible.
    expect(isAppVisible({}, "pi")).toBe(true);
    expect(
      getFirstVisibleApp({
        claude: false,
        "claude-desktop": false,
        codex: true,
      }),
    ).toBe("codex");
    expect(getFirstVisibleApp({})).toBe("claude");
    expect(
      getFirstVisibleApp({
        claude: false,
        "claude-desktop": false,
        codex: false,
        gemini: false,
        grokbuild: false,
        opencode: false,
        openclaw: false,
        hermes: false,
      }),
    ).toBe("pi");
    expect(getFirstVisibleApp(undefined)).toBe("claude");
  });

  it("validates app ids", () => {
    expect(isAppId("grokbuild")).toBe(true);
    expect(isAppId("toString")).toBe(false);
    expect(isAppId(42)).toBe(false);
  });
});
