import i18n from "i18next";
import { afterAll, beforeAll } from "vitest";
import enMain from "@/i18n/locales/en.json";

type Tree = { [key: string]: string | Tree };

function deepMerge(target: Tree, source: Tree): Tree {
  for (const [key, value] of Object.entries(source)) {
    const existing = target[key];
    target[key] =
      typeof value === "object" && typeof existing === "object"
        ? deepMerge({ ...existing }, value)
        : value;
  }
  return target;
}

// English copy of the main locale plus every feature locale (copy of lazily
// loaded features, see `src/i18n/featureLocales.ts`).
const featureEn = import.meta.glob<{ default: Tree }>(
  "../../src/i18n/features/*/en.json",
  { eager: true },
);
const en: Tree = Object.values(featureEn).reduce(
  (acc, module) => deepMerge(acc, module.default),
  deepMerge({}, enMain as Tree),
);

function pick(source: Tree, keys: string[]): Tree {
  const out: Tree = {};
  for (const key of keys) {
    const parts = key.split(".");
    let src: string | Tree | undefined = source;
    for (const part of parts) {
      src = typeof src === "object" ? src[part] : undefined;
    }
    if (src === undefined) {
      throw new Error(`no English locale has key "${key}"`);
    }
    let dst = out;
    for (const part of parts.slice(0, -1)) {
      dst = (dst[part] ??= {}) as Tree;
    }
    dst[parts[parts.length - 1]] = src;
  }
  return out;
}

/**
 * Load the real English translations of the given keys for the current
 * test file (into the active test language).
 *
 * Components used to pass English `defaultValue`s, which CCS-734 removed
 * (the keys exist in every locale); tests that assert on that English copy
 * declare the keys they rely on here, like `useZhLocale` (CCS-128).
 */
export function useEnLocale(keys: string[]): void {
  beforeAll(() => {
    i18n.addResourceBundle(
      i18n.language,
      "translation",
      pick(en, keys),
      true,
      true,
    );
  });
  afterAll(() => {
    i18n.removeResourceBundle(i18n.language, "translation");
    i18n.addResourceBundle(i18n.language, "translation", {}, true, true);
  });
}
