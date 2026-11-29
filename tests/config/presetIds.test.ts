import { describe, expect, it } from "vitest";
import { buildPresetIds, findPresetById, presetSlug } from "@/config/presetIds";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";

describe("stable preset ids (FE-02)", () => {
  it("slugifies names", () => {
    expect(presetSlug("Zhipu GLM")).toBe("zhipu-glm");
    expect(presetSlug("  Kimi-For-Coding! ")).toBe("kimi-for-coding");
    expect(presetSlug("智谱")).toBe("preset");
  });

  it("does not depend on list order", () => {
    const list = [{ name: "A" }, { name: "B" }, { name: "C" }];
    const reversed = [...list].reverse();
    const idOf = (arr: typeof list, name: string) =>
      buildPresetIds("x", arr)[arr.findIndex((p) => p.name === name)];
    expect(idOf(list, "B")).toBe(idOf(reversed, "B"));
  });

  it("de-duplicates equal names", () => {
    expect(buildPresetIds("x", [{ name: "Same" }, { name: "Same" }])).toEqual([
      "x-same",
      "x-same-2",
    ]);
  });

  const roundTrip = (app: string, presets: ReadonlyArray<{ name: string }>) => {
    const ids = buildPresetIds(app, presets);
    expect(new Set(ids).size).toBe(ids.length);
    presets.forEach((preset, i) => {
      expect(findPresetById(app, presets, ids[i])).toBe(preset);
    });
  };

  it("ids are unique for the bundled presets and round-trip", () => {
    roundTrip("claude", providerPresets);
    roundTrip("codex", codexProviderPresets);
  });

  it("still resolves legacy index ids", () => {
    expect(findPresetById("codex", codexProviderPresets, "codex-0")).toBe(
      codexProviderPresets[0],
    );
    expect(
      findPresetById("codex", codexProviderPresets, "nope"),
    ).toBeUndefined();
  });
});
