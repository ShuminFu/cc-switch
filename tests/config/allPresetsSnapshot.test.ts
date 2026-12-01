import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { universalProviderPresets } from "@/config/universalProviderPresets";
import snapshot from "./fixtures/allPresets.snapshot.json";

/**
 * REF-18 migration safety net: every preset array, serialised, must stay
 * deep-equal to the committed dump. A refactor of the preset code (registry
 * projections, shared helpers) must not change it; an intentional preset change
 * regenerates it in the same commit (`UPDATE_PRESET_SNAPSHOT=1 npx vitest run
 * tests/config/allPresetsSnapshot.test.ts`) and is listed in the commit message.
 */
const dumpAllPresets = () =>
  JSON.parse(
    JSON.stringify({
      claude: providerPresets,
      claudeDesktop: claudeDesktopProviderPresets,
      codex: codexProviderPresets,
      gemini: geminiProviderPresets,
      hermes: hermesProviderPresets,
      openclaw: openclawProviderPresets,
      opencode: opencodeProviderPresets,
      universal: universalProviderPresets,
    }),
  );

describe("all preset arrays (REF-18 snapshot)", () => {
  it("are deep-equal to the committed dump", async () => {
    const dump = dumpAllPresets();
    if (process.env.UPDATE_PRESET_SNAPSHOT === "1") {
      const fs = await import("node:fs");
      fs.writeFileSync(
        "tests/config/fixtures/allPresets.snapshot.json",
        JSON.stringify(dump, null, 2) + "\n",
      );
      return;
    }
    expect(dump).toStrictEqual(snapshot);
  });
});
