import { describe, expect, it } from "vitest";
import { getPresetEntries } from "@/config/presetRegistry";
import { ALL_APP_IDS } from "@/config/apps";

/**
 * Vendor registry safety net (CCS-098). For every app this pins:
 * - the ordered preset ids (a migration must not drop or reorder presets);
 * - the full exported preset of every vendor moved to src/config/vendors,
 *   so the generated entries deep-equal what the hand-written ones were.
 *
 * Snapshots are canonical JSON (sorted keys, `undefined` dropped), so a
 * generator may build the same object in a different key order. An
 * intended preset change updates the snapshot in the same commit.
 */
const MIGRATED_VENDORS = ["packycode", "aigocode", "cubence"];

const canonical = (value: unknown): unknown => {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>)
        .filter(([, v]) => v !== undefined)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([k, v]) => [k, canonical(v)]),
    );
  }
  return value;
};

describe("vendor registry snapshots (CCS-098)", () => {
  it.each(ALL_APP_IDS)("pins %s presets", async (appId) => {
    const entries = getPresetEntries(appId);
    const vendors = Object.fromEntries(
      MIGRATED_VENDORS.map((slug) => {
        const entry = entries.find((e) => e.id === `${appId}:${slug}`);
        expect(entry, `${appId}:${slug} exists`).toBeDefined();
        return [slug, canonical(entry!.preset)];
      }),
    );
    const snapshot = {
      ids: entries.map((e) => e.id),
      vendors,
    };
    await expect(`${JSON.stringify(snapshot, null, 2)}\n`).toMatchFileSnapshot(
      `./__snapshots__/vendors/${appId}.snap`,
    );
  });
});
