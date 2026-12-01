import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import {
  claudeDesktopProviderPresets,
  toClaudeDesktopPreset,
} from "@/config/claudeDesktopProviderPresets";
import snapshot from "./fixtures/claudeDesktopPresets.snapshot.json";

describe("Claude Desktop preset projection (REF-18)", () => {
  it("projects exactly the former hand-written preset list", () => {
    // The snapshot is the hand-written array as it was before the projection;
    // an intentional change to a Desktop preset updates it in the same commit.
    expect(
      JSON.parse(JSON.stringify(claudeDesktopProviderPresets)),
    ).toStrictEqual(snapshot);
  });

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
});
