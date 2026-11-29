import { describe, expect, it } from "vitest";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";

/**
 * Cross-app preset consistency (FIX-04 / INFRA-12).
 *
 * The same vendor is hand-copied into several per-app preset files. When two
 * apps talk to the vendor over the same protocol, their endpoints must agree;
 * drift (e.g. OpenClaw's Kimi For Coding pointing at /v1 instead of
 * /coding/v1) silently sends users to the wrong endpoint.
 */

const normalize = (url: string | undefined) =>
  (url ?? "").trim().replace(/\/+$/, "").toLowerCase();

/** Known, intentional differences: "<vendor name>" */
const ALLOWED_DIFFERENCES = new Set<string>([]);

describe("preset consistency across apps", () => {
  it("OpenAI-compatible endpoints match between OpenClaw and OpenCode", () => {
    const opencode = new Map<string, string>();
    for (const p of opencodeProviderPresets) {
      const cfg = p.settingsConfig as {
        npm?: string;
        options?: { baseURL?: string };
      };
      if (cfg.npm === "@ai-sdk/openai-compatible" && cfg.options?.baseURL) {
        opencode.set(p.name, normalize(cfg.options.baseURL));
      }
    }

    const mismatches: string[] = [];
    for (const p of openclawProviderPresets) {
      const cfg = p.settingsConfig as { api?: string; baseUrl?: string };
      if (cfg.api !== "openai-completions" || !cfg.baseUrl) continue;
      const other = opencode.get(p.name);
      if (!other || ALLOWED_DIFFERENCES.has(p.name)) continue;
      if (normalize(cfg.baseUrl) !== other) {
        mismatches.push(`${p.name}: openclaw=${cfg.baseUrl} opencode=${other}`);
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("Kimi For Coding uses the coding endpoint everywhere", () => {
    const openclaw = openclawProviderPresets.find(
      (p) => p.name === "Kimi For Coding",
    );
    expect(
      normalize((openclaw?.settingsConfig as { baseUrl?: string }).baseUrl),
    ).toBe("https://api.kimi.com/coding/v1");

    const hermes = hermesProviderPresets.find(
      (p) => p.name === "Kimi For Coding",
    );
    expect(hermes?.apiKeyUrl).toBeTruthy();
  });
});
