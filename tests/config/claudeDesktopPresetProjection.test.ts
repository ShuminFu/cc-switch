import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { toClaudeDesktopPreset } from "@/config/claudeDesktopProviderPresets";

// The projected Desktop list itself is covered by the all-preset snapshot
// (`allPresetsSnapshot.test.ts`).
describe("Claude Desktop preset projection (REF-18)", () => {
  it("derives route shape and mode from the Claude Code role models", () => {
    const byName = new Map(providerPresets.map((p) => [p.name, p]));
    const branded = toClaudeDesktopPreset(byName.get("DeepSeek")!);
    expect(branded.mode).toBe("proxy");
    expect(branded.baseUrl).toBe("https://api.deepseek.com/anthropic");
    expect(branded.modelRoutes?.every((r) => r.labelOverride)).toBe(true);

    const mapped = toClaudeDesktopPreset(byName.get("CherryIN")!);
    expect(mapped.mode).toBe("direct");
    expect(mapped.modelRoutes?.[0].upstreamModel).toBe(
      "anthropic/claude-sonnet-5",
    );

    const passthrough = toClaudeDesktopPreset(byName.get("PackyCode")!);
    expect(passthrough.mode).toBe("direct");
    expect(
      passthrough.modelRoutes?.every((r) => r.routeId === r.upstreamModel),
    ).toBe(true);
    expect(Object.values(passthrough)).not.toContain(undefined);
  });

  it("applies the registry's Desktop options", () => {
    const kimi = providerPresets.find((p) => p.name === "Kimi For Coding")!;
    const p = toClaudeDesktopPreset(kimi, {
      routes: "passthrough",
      mode: "proxy",
      supports1m: true,
    });
    expect(p.mode).toBe("proxy");
    expect(p.modelRoutes?.every((r) => r.supports1m)).toBe(true);
    expect(p.modelRoutes?.every((r) => r.routeId === r.upstreamModel)).toBe(
      true,
    );
  });
});
