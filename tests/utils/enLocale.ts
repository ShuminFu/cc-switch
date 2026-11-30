import i18n from "i18next";
import { afterAll, beforeAll } from "vitest";
import en from "@/i18n/locales/en.json";

type Tree = { [key: string]: string | Tree };

function pick(source: Tree, keys: string[]): Tree {
  const out: Tree = {};
  for (const key of keys) {
    const parts = key.split(".");
    let src: string | Tree | undefined = source;
    for (const part of parts) {
      src = typeof src === "object" ? src[part] : undefined;
    }
    if (src === undefined) {
      throw new Error(`en.json has no key "${key}"`);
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
      pick(en as Tree, keys),
      true,
      true,
    );
  });
  afterAll(() => {
    i18n.removeResourceBundle(i18n.language, "translation");
    i18n.addResourceBundle(i18n.language, "translation", {}, true, true);
  });
}
