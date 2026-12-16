import { describe, expect, it } from "vitest";
import { getPresetEntries } from "@/config/presetRegistry";
import { ALL_APP_IDS } from "@/config/apps";
import { VENDORS, vendorPresetIdentity } from "@/config/vendors";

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
const MIGRATED_VENDORS = Object.keys(VENDORS);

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

  it("keeps the registry records consistent", () => {
    expect(MIGRATED_VENDORS).toEqual(["packycode", "aigocode", "cubence"]);
    for (const vendor of Object.values(VENDORS)) {
      expect(vendor.rootEndpoints[0]).toBe(vendor.rootBaseUrl);
      expect(vendor.versionedEndpoints[0]).toBe(vendor.versionedBaseUrl);
      expect(vendor.versionedEndpoints).toHaveLength(
        vendor.rootEndpoints.length,
      );
    }
  });

  it("gives every app's entry of a vendor the registry's identity", () => {
    for (const vendor of Object.values(VENDORS)) {
      const identity = vendorPresetIdentity(vendor);
      for (const appId of ALL_APP_IDS) {
        const entry = getPresetEntries(appId).find(
          (e) => e.id === `${appId}:${vendor.id}`,
        );
        expect(entry?.preset, `${appId}:${vendor.id}`).toMatchObject(identity);
      }
    }
  });

  it("hands each preset its own endpoint list", () => {
    const [a, b] = ["claude", "claude-desktop"].map(
      (appId) =>
        getPresetEntries(appId as "claude" | "claude-desktop").find((e) =>
          e.id.endsWith(":packycode"),
        )!.preset as { endpointCandidates?: string[] },
    );
    expect(a.endpointCandidates).toEqual(b.endpointCandidates);
    expect(a.endpointCandidates).not.toBe(b.endpointCandidates);
  });
});
