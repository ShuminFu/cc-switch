import { describe, expect, it } from "vitest";
import {
  APP_CAPABILITIES,
  APP_IDS,
  PROXY_APP_IDS,
  getAppLabel,
} from "@/config/appConfig";

const sources = import.meta.glob<string>(
  [
    "/src/components/proxy/**/*.{ts,tsx}",
    "/src/components/settings/ProxyTabContent.tsx",
    "/src/components/usage/PricingConfigPanel.tsx",
  ],
  { query: "?raw", import: "default", eager: true },
);

describe("PROXY_APP_IDS (CCS-183)", () => {
  it("lists exactly the apps with failover/proxy takeover", () => {
    expect([...PROXY_APP_IDS]).toEqual(
      APP_IDS.filter(
        (id) =>
          APP_CAPABILITIES[id].failover && APP_CAPABILITIES[id].proxyTakeover,
      ),
    );
  });

  it("labels apps from APP_ICON_MAP", () => {
    expect(getAppLabel("grokbuild")).toBe("Grok Build");
    expect(getAppLabel("claude")).toBe("Claude");
  });

  it("proxy UIs carry no hand-written app lists or app-label ternaries", () => {
    const offenders = Object.entries(sources)
      .filter(
        ([, source]) =>
          /\[\s*"(claude|codex|gemini|grokbuild)"\s*,\s*"(claude|codex|gemini|grokbuild)"/.test(
            source,
          ) || /===\s*"(claude|codex|gemini|grokbuild)"\s*\?\s*"/.test(source),
      )
      .map(([path]) => path);
    expect(Object.keys(sources).length).toBeGreaterThan(3);
    expect(offenders).toEqual([]);
  });
});
