import { describe, expect, it } from "vitest";
import { providerPresets } from "@/config/claudeProviderPresets";
import { codexProviderPresets } from "@/config/codexProviderPresets";
import { geminiProviderPresets } from "@/config/geminiProviderPresets";
import { opencodeProviderPresets } from "@/config/opencodeProviderPresets";
import { openclawProviderPresets } from "@/config/openclawProviderPresets";
import { hermesProviderPresets } from "@/config/hermesProviderPresets";
import { claudeDesktopProviderPresets } from "@/config/claudeDesktopProviderPresets";
import { isPresetVendorId, listPresetVendors } from "@/config/presets/vendors";
import { buildPresetIds } from "@/config/presetIds";
import snapshot from "../fixtures/providerPresets.snapshot.json";

const lists = {
  claude: providerPresets,
  codex: codexProviderPresets,
  gemini: geminiProviderPresets,
  opencode: opencodeProviderPresets,
  openclaw: openclawProviderPresets,
  hermes: hermesProviderPresets,
  "claude-desktop": claudeDesktopProviderPresets,
};

interface Preset {
  id?: string;
  vendorId?: string;
  name: string;
}

/** Preset without the identity fields FE-02 added. */
function withoutIdentity(preset: object): object {
  const rest: Record<string, unknown> = { ...preset };
  delete rest.id;
  delete rest.vendorId;
  return rest;
}

/**
 * JSON with only the top-level keys sorted: nested key order is kept because
 * it is what users see in the config editor.
 */
function canonical(preset: object): string {
  return JSON.stringify(
    Object.fromEntries(
      Object.entries(withoutIdentity(preset)).sort(([a], [b]) =>
        a.localeCompare(b),
      ),
    ),
  );
}

describe("preset vendor registry (FE-02)", () => {
  it("vendor records are unique and JSON-serializable", () => {
    const vendors = listPresetVendors();
    expect(JSON.parse(JSON.stringify(vendors))).toEqual(vendors);
    expect(new Set(vendors.map((v) => v.id)).size).toBe(vendors.length);
  });

  describe.each(Object.entries(lists))("%s presets", (app, list) => {
    const presets: ReadonlyArray<Preset> = list;

    it("every preset has a resolvable vendorId and a stable id", () => {
      for (const preset of presets) {
        expect(isPresetVendorId(preset.vendorId ?? "")).toBe(true);
        expect(preset.id).toBe(`${preset.vendorId}.${app}`);
      }
    });

    it("ids are unique and preferred by buildPresetIds", () => {
      const ids = presets.map((p) => p.id);
      expect(new Set(ids).size).toBe(ids.length);
      expect(buildPresetIds(app, presets)).toEqual(ids);
    });

    it("matches the pre-refactor snapshot", () => {
      const expected = snapshot[app as keyof typeof snapshot] as object[];
      // Same order, same values, same nested key order.
      expect(presets.map(canonical)).toEqual(expected.map(canonical));
      // Deep equality as well (also sees keys holding `undefined`).
      expect(presets.map(withoutIdentity)).toEqual(expected);
    });
  });
});
