/**
 * Signed remote preset feed (FEAT-05): merge the verified payload into the
 * bundled preset arrays.
 *
 * The Rust side verifies the ed25519 signature, the schema and the minimum app
 * version and only then hands the payload over (`get_preset_feed_status`), so
 * everything here works on trusted data. The feed can only add or modify
 * presets; it never sees user providers.
 *
 * - `vendors[name]` is a REF-18 registry entry (or part of one). Its fields
 *   replace the bundled entry's top-level fields, and every app the vendor is
 *   published to gets the preset re-projected from the merged entry — so a feed
 *   entry with endpoints and models adds a new vendor to every compatible app.
 *   For a preset that is not a registry vendor, only the metadata fields
 *   (`websiteUrl`, `apiKeyUrl`, …) are applied;
 * - `presets[app]` entries modify the bundled preset with the same `name`
 *   (shallow merge: a supplied `settingsConfig` replaces the bundled one) or,
 *   when no preset has that name and the entry is complete, are appended.
 */
import {
  VENDORS,
  VENDOR_ENTRY_KEYS,
  VENDOR_META_KEYS,
  type VendorEntry,
} from "./vendors/registry";
import {
  insertBeforeCustomTemplates,
  projectVendorPreset,
  vendorApps,
} from "./vendors/projections";

export const PRESET_FEED_APPS = [
  "claude",
  "claudeDesktop",
  "codex",
  "gemini",
  "opencode",
  "openclaw",
  "hermes",
] as const;

export type PresetFeedApp = (typeof PRESET_FEED_APPS)[number];

export interface PresetFeedPayload {
  schema: number;
  vendors?: Record<string, Partial<VendorEntry>>;
  presets?: Partial<Record<PresetFeedApp, Record<string, unknown>[]>>;
  pricing?: unknown;
  balanceAdapters?: unknown[];
}

type Named = { name: string };

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

function pick(
  source: Record<string, unknown> | undefined,
  keys: readonly string[],
): Record<string, unknown> | undefined {
  if (!source) return undefined;
  const out: Record<string, unknown> = {};
  for (const key of keys) {
    if (source[key] !== undefined) out[key] = clone(source[key]);
  }
  return out;
}

/**
 * The registry entry a feed vendor stands for: the bundled entry with the
 * feed's fields replacing whole top-level fields. `undefined` when the result
 * is not a projectable vendor (no website or no endpoints).
 */
export function feedVendorEntry(
  name: string,
  feed: Partial<VendorEntry> | undefined,
): VendorEntry | undefined {
  const bundled = (VENDORS as Record<string, VendorEntry>)[name];
  if (!feed && !bundled) return undefined;
  const merged = {
    ...(bundled ? clone(bundled) : {}),
    ...pick(feed as Record<string, unknown>, VENDOR_ENTRY_KEYS),
  } as VendorEntry;
  return typeof merged.websiteUrl === "string" && merged.endpoints
    ? merged
    : undefined;
}

/** A feed entry may be appended only when it is a usable preset on its own. */
function isCompletePreset(entry: Record<string, unknown>): boolean {
  return (
    typeof entry.name === "string" &&
    entry.name.trim() !== "" &&
    typeof entry.websiteUrl === "string" &&
    typeof entry.settingsConfig === "object" &&
    entry.settingsConfig !== null
  );
}

/** Pure merge of one app's bundled presets with the feed. */
export function mergePresetFeed<T extends Named>(
  bundled: readonly T[],
  app: PresetFeedApp,
  payload: PresetFeedPayload | null | undefined,
): T[] {
  if (!payload) return [...bundled];
  const vendors = payload.vendors ?? {};

  // Feed vendors that project into this app (registry entry + feed fields).
  const projected = new Map<string, T>();
  for (const [name, feed] of Object.entries(vendors)) {
    if (!name.trim()) continue;
    const entry = feedVendorEntry(name, feed);
    if (entry && vendorApps(entry).includes(app)) {
      projected.set(name, projectVendorPreset<T>(app, name, entry));
    }
  }

  const entries = (payload.presets?.[app] ?? []).filter(
    (e): e is Record<string, unknown> & Named =>
      typeof e?.name === "string" && e.name.trim() !== "",
  );
  const byName = new Map(entries.map((e) => [e.name, e]));

  const merged = bundled.map((preset) => {
    const base =
      projected.get(preset.name) ??
      (vendors[preset.name]
        ? ({
            ...preset,
            ...pick(
              vendors[preset.name] as Record<string, unknown>,
              VENDOR_META_KEYS,
            ),
          } as T)
        : preset);
    const entry = byName.get(preset.name);
    return entry ? ({ ...base, ...clone(entry) } as T) : base;
  });

  const known = new Set(bundled.map((p) => p.name));
  const added = [...projected.entries()]
    .filter(([name]) => !known.has(name))
    .map(([name, preset]) => {
      known.add(name);
      const entry = byName.get(name);
      return entry ? ({ ...preset, ...clone(entry) } as T) : preset;
    });
  insertBeforeCustomTemplates(merged, added);

  for (const entry of entries) {
    if (known.has(entry.name) || !isCompletePreset(entry)) continue;
    known.add(entry.name);
    const meta = pick(
      vendors[entry.name] as Record<string, unknown> | undefined,
      VENDOR_META_KEYS,
    );
    merged.push({ ...meta, ...clone(entry) } as unknown as T);
  }
  return merged;
}
