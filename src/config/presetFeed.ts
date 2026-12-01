/**
 * Signed remote preset feed (FEAT-05): merge the verified payload into the
 * bundled preset arrays.
 *
 * The Rust side verifies the ed25519 signature, the schema and the minimum app
 * version and only then hands the payload over (`get_preset_feed_status`), so
 * everything here works on trusted data. The feed can only add or modify
 * presets; it never sees user providers.
 *
 * - `vendors[name]` overrides registry metadata (REF-18 `registry.json` shape)
 *   on every app's preset of that name;
 * - `presets[app]` entries modify the bundled preset with the same `name`
 *   (shallow merge: a supplied `settingsConfig` replaces the bundled one) or,
 *   when no preset has that name and the entry is complete, are appended.
 */
import { VENDOR_META_KEYS, type VendorMeta } from "./vendors/registry";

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
  vendors?: Record<string, Partial<VendorMeta>>;
  presets?: Partial<Record<PresetFeedApp, Record<string, unknown>[]>>;
  pricing?: unknown;
  balanceAdapters?: unknown[];
}

type Named = { name: string };

const clone = <T>(value: T): T => JSON.parse(JSON.stringify(value)) as T;

function vendorFields(meta: Partial<VendorMeta> | undefined) {
  if (!meta) return undefined;
  const out: Record<string, unknown> = {};
  for (const key of VENDOR_META_KEYS) {
    if (meta[key] !== undefined) out[key] = meta[key];
  }
  return out;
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
  const entries = (payload.presets?.[app] ?? []).filter(
    (e): e is Record<string, unknown> & Named =>
      typeof e?.name === "string" && e.name.trim() !== "",
  );
  const byName = new Map(entries.map((e) => [e.name, e]));

  const merged = bundled.map((preset) => {
    const meta = vendorFields(vendors[preset.name]);
    const entry = byName.get(preset.name);
    if (!meta && !entry) return preset;
    return { ...preset, ...meta, ...(entry ? clone(entry) : {}) } as T;
  });

  const known = new Set(bundled.map((p) => p.name));
  for (const entry of entries) {
    if (known.has(entry.name) || !isCompletePreset(entry)) continue;
    known.add(entry.name);
    const meta = vendorFields(vendors[entry.name]);
    merged.push({ ...meta, ...clone(entry) } as unknown as T);
  }
  return merged;
}
