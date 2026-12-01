/**
 * Coordination between the startup i18n setup (`./index.ts`) and the
 * lazily loaded feature locales (`./featureLocales.ts`) without a static
 * import between them, so neither pulls the other into its chunk.
 *
 * - The locale backend asks the registered extension for the feature
 *   bundles of a language it is loading and merges them into the main
 *   bundle, so a language switch shows the copy of open lazy views at once
 *   (CCS-1034).
 * - Every in-flight locale load is tracked, so the missing-key safety net
 *   (CCS-1101) only loads English after pending loads settle.
 */
import type { ResourceKey } from "i18next";

type Extension = (language: string) => Promise<ResourceKey[]>;

let extension: Extension | null = null;
const inFlight = new Set<Promise<unknown>>();

/** Tracks a locale load until it settles; returns the same promise. */
export function trackLocaleLoad<T>(load: Promise<T>): Promise<T> {
  inFlight.add(load);
  const done = () => {
    inFlight.delete(load);
  };
  load.then(done, done);
  return load;
}

/** Resolves once no tracked locale load is pending. */
export async function localeLoadsSettled(): Promise<void> {
  while (inFlight.size > 0) {
    await Promise.allSettled([...inFlight]);
  }
}

export function setLocaleExtension(next: Extension): void {
  extension = next;
}

/** Feature bundles to merge into `language`'s main bundle. */
export function extendLocale(language: string): Promise<ResourceKey[]> {
  if (!extension) return Promise.resolve([]);
  return trackLocaleLoad(extension(language)).catch(() => []);
}

type Tree = { [key: string]: unknown };
const isTree = (value: unknown): value is Tree =>
  typeof value === "object" && value !== null && !Array.isArray(value);

/**
 * Deep merge that copies only the objects it changes, so cached locale
 * modules are never mutated.
 */
export function mergeResources(base: ResourceKey, extras: ResourceKey[]) {
  const merge = (target: Tree, source: Tree): Tree => {
    const out: Tree = { ...target };
    for (const [key, value] of Object.entries(source)) {
      out[key] =
        isTree(out[key]) && isTree(value)
          ? merge(out[key] as Tree, value)
          : value;
    }
    return out;
  };
  return extras.reduce<ResourceKey>(
    (acc, extra) =>
      isTree(acc) && isTree(extra) ? (merge(acc, extra) as ResourceKey) : acc,
    base,
  );
}
