// CCS-1103: the main locale keeps only copy startup modules reference.
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  flatten,
  isStartupKey,
  keyReferences,
  unflatten,
} from "../../scripts/split-locales.mjs";

const root = path.resolve(import.meta.dirname, "../..");

describe("split-locales", () => {
  it("finds literal keys and template prefixes", () => {
    const refs = keyReferences(
      't("provider.add"); t(`apps.${id}`); t(`health.state.${s}.label`); x = "not a key";',
    );
    expect([...refs.literals]).toEqual(["provider.add"]);
    expect([...refs.prefixes].sort()).toEqual(["apps.", "health.state."]);
  });

  it("keeps referenced keys, their children, plurals and dynamic groups", () => {
    const refs = {
      literals: new Set(["provider.add", "usage.count", "settings.lifecycle"]),
      prefixes: new Set(["health.state."]),
    };
    expect(isStartupKey("provider.add", refs)).toBe(true);
    expect(isStartupKey("usage.count_other", refs)).toBe(true);
    expect(isStartupKey("settings.lifecycle.title", refs)).toBe(true);
    expect(isStartupKey("health.state.open", refs)).toBe(true);
    expect(isStartupKey("apps.claude", refs)).toBe(true);
    expect(isStartupKey("provider.edit", refs)).toBe(false);
    expect(isStartupKey("settings.tabGeneral", refs)).toBe(false);
  });

  it("round-trips a locale tree", () => {
    const tree = { a: { b: "1", c: { d: "2" } }, e: "3" };
    expect(unflatten(flatten(tree))).toEqual(tree);
  });

  it("keeps the English main locale within 70 KB, the rest in `views`", () => {
    const main = fs.statSync(path.join(root, "src/i18n/locales/en.json")).size;
    expect(main).toBeLessThanOrEqual(70 * 1024);
    for (const lng of ["en", "zh", "zh-TW", "ja", "de"]) {
      const mainKeys = Object.keys(
        flatten(
          JSON.parse(
            fs.readFileSync(
              path.join(root, `src/i18n/locales/${lng}.json`),
              "utf8",
            ),
          ),
        ),
      );
      const viewKeys = Object.keys(
        flatten(
          JSON.parse(
            fs.readFileSync(
              path.join(root, `src/i18n/features/views/${lng}.json`),
              "utf8",
            ),
          ),
        ),
      );
      // No key lives in both places.
      const overlap = mainKeys.filter((k) => viewKeys.includes(k));
      expect(overlap, lng).toEqual([]);
    }
  });
});
