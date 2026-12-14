import { describe, expect, it } from "vitest";
import {
  PRESET_CATALOGS,
  findPresetEntry,
  getPresetEntries,
  isPresetCatalogApp,
  toPresetEntries,
  type PresetCatalogApp,
} from "@/config/presetCatalogs";
import { VENDORS } from "@/config/vendors";

const sources = import.meta.glob<string>("/src/config/**/*.ts", {
  query: "?raw",
  import: "default",
  eager: true,
});

const apps = Object.keys(PRESET_CATALOGS) as PresetCatalogApp[];

describe("preset catalogs (CCS-199)", () => {
  it("gives every preset a unique, index-free id", () => {
    for (const app of apps) {
      const ids = getPresetEntries(app).map((entry) => entry.id);
      expect(new Set(ids).size, app).toBe(ids.length);
      for (const id of ids) {
        expect(id.startsWith(`${app}:`), id).toBe(true);
        expect(id).not.toMatch(/:\d+$/);
      }
    }
  });

  it("keeps every other id on the same preset when one is hidden or moved", () => {
    for (const app of apps) {
      const presets = [...PRESET_CATALOGS[app]];
      const before = new Map(
        toPresetEntries(app, presets).map((e) => [e.id, e.preset]),
      );
      const [first, ...rest] = presets;
      const hiddenAndReordered = toPresetEntries(app, rest.reverse());
      for (const entry of hiddenAndReordered) {
        expect(before.get(entry.id), entry.id).toBe(entry.preset);
      }
      expect(hiddenAndReordered.some((e) => e.preset === first)).toBe(false);
    }
  });

  it("resolves ids back to the same preset", () => {
    const entry = getPresetEntries("codex")[3];
    expect(findPresetEntry("codex", entry.id)?.preset).toBe(entry.preset);
    expect(findPresetEntry("codex", "codex-3")).toBeUndefined();
    expect(findPresetEntry("codex", undefined)).toBeUndefined();
    expect(isPresetCatalogApp("grokbuild")).toBe(false);
  });

  it("excludes hidden Claude presets from the picker catalog", () => {
    expect(PRESET_CATALOGS.claude.some((p) => p.hidden)).toBe(false);
  });
});

describe("vendor registry (CCS-199)", () => {
  it("declares the Shengsuanyun referral code only once", () => {
    const files = Object.entries(sources)
      .filter(([, source]) => source.includes("CH_4HHXMRYF"))
      .map(([path]) => path);
    expect(files).toEqual(["/src/config/vendors.ts"]);
    expect(
      sources["/src/config/vendors.ts"].match(/CH_4HHXMRYF/g),
    ).toHaveLength(1);
  });

  // Preset name -> vendor id, read from `name: "...", ...vendorFields("id")`.
  const vendorByName = () => {
    const byName: Record<string, Set<string>> = {};
    const usage: Record<string, Set<string>> = {};
    for (const [path, source] of Object.entries(sources)) {
      for (const match of source.matchAll(
        /name: "([^"]+)",\s*\.\.\.vendorFields\("([^"]+)"\)/g,
      )) {
        (byName[match[1]] ??= new Set()).add(match[2]);
        (usage[match[2]] ??= new Set()).add(path);
      }
    }
    return { byName, usage };
  };

  it("every catalog preset of a registered vendor carries its shared fields", () => {
    const { byName } = vendorByName();
    expect(byName["Shengsuanyun"]).toEqual(new Set(["shengsuanyun"]));
    for (const app of apps) {
      for (const preset of PRESET_CATALOGS[app]) {
        const vendors = byName[preset.name];
        if (!vendors) continue;
        expect(vendors.size, preset.name).toBe(1);
        const [vendor] = [...vendors] as (keyof typeof VENDORS)[];
        expect(preset, `${app}:${preset.name}`).toMatchObject(VENDORS[vendor]);
      }
    }
  });

  it("only registers vendors shared by several catalogs, and uses each one", () => {
    const { usage } = vendorByName();
    for (const id of Object.keys(VENDORS)) {
      expect(usage[id]?.size ?? 0, id).toBeGreaterThanOrEqual(2);
    }
  });
});
