import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  ALL_APPS_VISIBLE,
  APP_ORDER,
  APP_REGISTRY,
  DIRECTORY_APPS,
  appHas,
  appsWith,
  featureAppOf,
  isAppId,
} from "@/config/appRegistry";
import { APP_IDS, MCP_APP_IDS, SKILLS_APP_IDS } from "@/config/appConfig";
import { DIRECTORY_KEY_TO_SETTINGS_FIELD } from "@/hooks/useDirectorySettings";

describe("app registry (CCS-1210)", () => {
  it("orders apps by their registry position", () => {
    expect(APP_ORDER).toEqual([
      "claude",
      "claude-desktop",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
    ]);
    expect(APP_IDS).toBe(APP_ORDER);
  });

  it("derives every per-app list from the registry", () => {
    const ids = Object.keys(APP_REGISTRY);
    expect(Object.keys(ALL_APPS_VISIBLE).sort()).toEqual([...ids].sort());
    expect(Object.values(ALL_APPS_VISIBLE).every(Boolean)).toBe(true);
    expect(SKILLS_APP_IDS).not.toContain("openclaw");
    expect(SKILLS_APP_IDS).not.toContain("claude-desktop");
    expect(MCP_APP_IDS).toEqual(SKILLS_APP_IDS);
    expect(DIRECTORY_APPS).not.toContain("claude-desktop");
    expect(Object.keys(DIRECTORY_KEY_TO_SETTINGS_FIELD)).toEqual(
      DIRECTORY_APPS,
    );
    expect(DIRECTORY_KEY_TO_SETTINGS_FIELD.grokbuild).toBe("grokConfigDir");
  });

  it("answers capability and identity questions", () => {
    expect(isAppId("hermes")).toBe(true);
    expect(isAppId("nope")).toBe(false);
    expect(isAppId(null)).toBe(false);
    expect(featureAppOf("claude-desktop")).toBe("claude");
    expect(featureAppOf("codex")).toBe("codex");
    expect(appHas("openclaw", "skills")).toBe(false);
    expect(appsWith("terminal")).toEqual(["claude", "codex", "gemini"]);
    expect(appsWith("removeFromConfig")).toEqual([
      "opencode",
      "openclaw",
      "hermes",
    ]);
    expect(appsWith("sessions")).toEqual(APP_ORDER);
  });

  it("keeps App.tsx free of per-app lists and under 550 lines", () => {
    const source = readFileSync(
      path.resolve(__dirname, "../../src/App.tsx"),
      "utf8",
    );
    expect(source.split("\n").length).toBeLessThan(550);
    expect(source).not.toMatch(/VALID_APPS|ALL_APPS_VISIBLE:\s*VisibleApps/);
    expect(source).not.toMatch(/sharedFeatureApp !== "claude"/);
    expect(source).not.toMatch(/activeApp === "(opencode|hermes)"/);
  });
});
