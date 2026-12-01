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
import allowList from "./fixtures/presetSnapshotAllowList.json";

/**
 * REF-18 migration safety net: every preset array, serialised, must stay
 * deep-equal to the committed dump of the former hand-written arrays, except
 * the fields listed in `presetSnapshotAllowList.json` — deliberate drift fixes,
 * each with a one-line reason. A refactor of the preset code (registry
 * projections, shared helpers) must not change anything else.
 *
 * An intentional preset change adds an allow-list entry, or regenerates the
 * dump in the same commit (`UPDATE_PRESET_SNAPSHOT=1 npx vitest run
 * tests/config/allPresetsSnapshot.test.ts` writes the current arrays and then
 * the allow-list entries become stale and must be removed) and is listed in the
 * commit message.
 */
type Json = Record<string, unknown>;
type AllowEntry = {
  app: string;
  preset: string;
  path: string[];
  reason: string;
};

const dumpAllPresets = (): Record<string, Json[]> =>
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

const getPath = (obj: unknown, path: string[]): unknown =>
  path.reduce<unknown>(
    (node, key) =>
      node && typeof node === "object" ? (node as Json)[key] : undefined,
    obj,
  );

/** Copy the allow-listed field from the dump into the expectation. */
function setPath(target: Json, path: string[], value: unknown) {
  const parent = getPath(target, path.slice(0, -1)) as Json;
  const key = path[path.length - 1];
  if (value === undefined) delete parent[key];
  else parent[key] = value;
}

describe("all preset arrays (REF-18 snapshot)", () => {
  it("are deep-equal to the committed dump, except allow-listed drift fixes", async () => {
    const dump = dumpAllPresets();
    if (process.env.UPDATE_PRESET_SNAPSHOT === "1") {
      const fs = await import("node:fs");
      fs.writeFileSync(
        "tests/config/fixtures/allPresets.snapshot.json",
        JSON.stringify(dump, null, 2) + "\n",
      );
      return;
    }
    const expected = JSON.parse(JSON.stringify(snapshot)) as Record<
      string,
      Json[]
    >;
    for (const entry of allowList as AllowEntry[]) {
      const label = `${entry.app}/${entry.preset}/${entry.path.join(".")}`;
      expect(entry.reason.trim(), label).not.toBe("");
      const before = expected[entry.app]?.find((p) => p.name === entry.preset);
      const after = dump[entry.app]?.find((p) => p.name === entry.preset);
      expect(before, label).toBeDefined();
      expect(after, label).toBeDefined();
      // A stale entry (the field no longer differs) must be removed.
      expect(getPath(after, entry.path), label).not.toEqual(
        getPath(before, entry.path),
      );
      setPath(before!, entry.path, getPath(after, entry.path));
    }
    expect(dump).toStrictEqual(expected);
  });
});
