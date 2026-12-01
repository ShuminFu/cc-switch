import i18n from "i18next";
import { afterAll, beforeAll } from "vitest";
import zhMain from "@/i18n/locales/zh.json";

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

// The main locale plus every feature locale (CCS-1103 moved the copy of
// lazily loaded views into the `views` feature).
const featureZh = import.meta.glob<{ default: Tree }>(
  "../../src/i18n/features/*/zh.json",
  { eager: true },
);
const zh: Tree = Object.values(featureZh).reduce(
  (acc, module) => deepMerge(acc, module.default),
  deepMerge({}, zhMain as Tree),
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
      throw new Error(`zh.json has no key "${key}"`);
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
 * Load the real zh translations of the given keys for the current test file.
 *
 * The global test setup initialises i18next with empty resources, so `t()`
 * returns the key. Components used to pass Chinese `defaultValue`s, which
 * were removed in CCS-128; tests that assert on that Chinese copy declare
 * the keys they rely on here instead.
 */
export function useZhLocale(keys: string[]): void {
  beforeAll(() => {
    i18n.addResourceBundle("zh", "translation", pick(zh, keys), true);
  });
  afterAll(() => {
    i18n.removeResourceBundle("zh", "translation");
    i18n.addResourceBundle("zh", "translation", {}, true, true);
  });
}
