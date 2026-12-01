import { describe, expect, it } from "vitest";
import {
  APP_CAPABILITIES,
  APP_IDS,
  MCP_APP_IDS,
  PER_PROVIDER_ROUTING_APPS,
  PROXY_TAKEOVER_APPS,
  SKILLS_APP_IDS,
} from "@/config/appConfig";

describe("app capabilities (REF-10)", () => {
  it("covers every app id", () => {
    expect(Object.keys(APP_CAPABILITIES).sort()).toEqual([...APP_IDS].sort());
  });

  it("keeps the literal proxy takeover list in sync with the Rust table", () => {
    expect([...PROXY_TAKEOVER_APPS]).toEqual(
      APP_IDS.filter((id) => APP_CAPABILITIES[id].proxyTakeover),
    );
  });

  it("routes the additive apps per provider (FEAT-09)", () => {
    expect([...PER_PROVIDER_ROUTING_APPS]).toEqual([
      "opencode",
      "openclaw",
      "hermes",
    ]);
    for (const app of PER_PROVIDER_ROUTING_APPS) {
      expect(APP_CAPABILITIES[app].proxyTakeover).toBe(true);
    }
  });

  it("derives the panel app lists from the table", () => {
    expect(SKILLS_APP_IDS).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "hermes",
    ]);
    // OpenClaw has MCP (`mcp.servers`, FEAT-10) but no skills
    expect(MCP_APP_IDS).toEqual([
      "claude",
      "codex",
      "gemini",
      "grokbuild",
      "opencode",
      "openclaw",
      "hermes",
    ]);
    // every MCP-capable app has a flag in the generated `McpApps` (REF-24)
    expect(MCP_APP_IDS).toEqual(
      APP_IDS.filter((id) => APP_CAPABILITIES[id].mcp),
    );
    expect(APP_CAPABILITIES.openclaw.mcp).toBe(true);
    expect(APP_CAPABILITIES.openclaw.skills).toBe(false);
    expect(APP_CAPABILITIES["claude-desktop"].prompts).toBe(false);
  });
});
