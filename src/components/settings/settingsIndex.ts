import type { TFunction } from "i18next";
import { SETTINGS_INDEX, type SettingsEntry } from "./settingsIndexEntries";

export {
  SETTINGS_INDEX,
  type SettingsEntry,
  type SettingsTab,
} from "./settingsIndexEntries";

const byId = new Map(SETTINGS_INDEX.map((entry) => [entry.id, entry]));

export const getSettingsEntry = (id: string) => byId.get(id);

const normalize = (text: string) =>
  text.normalize("NFKC").toLowerCase().replace(/\s+/g, " ").trim();

/**
 * Settings whose label (or description) contains every word of the query,
 * in the current language or in English; label matches come first.
 */
export function searchSettings(
  query: string,
  t: TFunction,
  tFallback?: TFunction,
): SettingsEntry[] {
  const needle = normalize(query);
  if (!needle) return [];
  const words = needle.split(" ");
  const scored: Array<[number, SettingsEntry]> = [];
  for (const entry of SETTINGS_INDEX) {
    const labels = [t(entry.labelKey), tFallback?.(entry.labelKey)]
      .filter((x): x is string => Boolean(x))
      .map(normalize);
    const extras = (entry.keywordKeys ?? [])
      .flatMap((key) => [t(key), tFallback?.(key)])
      .filter((x): x is string => Boolean(x))
      .map(normalize);
    const labelHit = labels.some((label) => label.includes(needle));
    const wordsHit = words.every((word) =>
      [...labels, ...extras].some((text) => text.includes(word)),
    );
    if (labelHit) scored.push([0, entry]);
    else if (wordsHit) scored.push([1, entry]);
  }
  return scored.sort((a, b) => a[0] - b[0]).map(([, entry]) => entry);
}

/** Deep link to a setting, handled by App (`#settings/<id>`). */
export const settingsHash = (id: string) => `#settings/${id}`;

export const parseSettingsHash = (hash: string): string | null => {
  const match = /^#settings\/([\w-]+)$/.exec(hash);
  return match && byId.has(match[1]) ? match[1] : null;
};
