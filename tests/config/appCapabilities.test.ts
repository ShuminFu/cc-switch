import { describe, expect, it } from "vitest";
import { getAppCapabilities } from "@/config/appCapabilities";

describe("getAppCapabilities", () => {
  it("marks additive-mode apps (incl. Hermes) as provider-key editable", () => {
    expect(getAppCapabilities("opencode").providerKeyEditable).toBe(true);
    expect(getAppCapabilities("openclaw").providerKeyEditable).toBe(true);
    expect(getAppCapabilities("hermes").providerKeyEditable).toBe(true);
  });

  it("keeps switch-mode apps non-editable", () => {
    for (const app of [
      "claude",
      "codex",
      "gemini",
      "grokbuild",
      "claude-desktop",
    ] as const) {
      expect(getAppCapabilities(app).providerKeyEditable).toBe(false);
    }
  });
});
