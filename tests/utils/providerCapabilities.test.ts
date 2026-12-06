import { describe, expect, it } from "vitest";
import type { AppId } from "@/lib/api";
import {
  CODEX_OFFICIAL_PROVIDER_ID,
  isAdditiveProviderApp,
  supportsOfficialProxyTakeover,
} from "@/utils/providerCapabilities";

describe("isAdditiveProviderApp", () => {
  // Exhaustive over AppId: adding an app without classifying it here fails tsc.
  const expected: Record<AppId, boolean> = {
    claude: false,
    "claude-desktop": false,
    codex: false,
    gemini: false,
    grokbuild: false,
    opencode: true,
    openclaw: true,
    hermes: true,
  };

  it.each(Object.entries(expected) as Array<[AppId, boolean]>)(
    "%s → %s",
    (appId, additive) => {
      expect(isAdditiveProviderApp(appId)).toBe(additive);
    },
  );
});

describe("supportsOfficialProxyTakeover", () => {
  it("only accepts the official Codex seed provider", () => {
    expect(
      supportsOfficialProxyTakeover("codex", {
        id: CODEX_OFFICIAL_PROVIDER_ID,
        category: "official",
      }),
    ).toBe(true);
    expect(
      supportsOfficialProxyTakeover("codex", {
        id: CODEX_OFFICIAL_PROVIDER_ID,
        category: "custom",
      }),
    ).toBe(false);
    expect(
      supportsOfficialProxyTakeover("claude", {
        id: CODEX_OFFICIAL_PROVIDER_ID,
        category: "official",
      }),
    ).toBe(false);
  });
});
