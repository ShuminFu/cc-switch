// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Static guard: every literal i18n key used in `src/` must exist in en.json.
 *
 * Component tests initialise i18next with empty resources (tests/setupTests.ts),
 * so a missing key never fails them; at runtime the `defaultValue` (often
 * Chinese) leaks to en/ja users instead. This test scans the source text.
 *
 * Template-literal keys (e.g. `usage.appFilter.${type}`) are out of scope
 * here; tests/i18n/dynamicKeys.test.ts covers those families.
 */

const SRC_DIR = path.resolve(__dirname, "../../src");
const CONFIG_DIR = path.join(SRC_DIR, "config");
const LOCALES_DIR = path.join(SRC_DIR, "i18n", "locales");
const LOCALES = ["en", "zh", "zh-TW", "ja"] as const;

// `t("key"` / `i18n.t("key"` / `i18next.t("key"`, not `foo.t(` or `xt(`.
const T_CALL_RE = /(?<![\w.$])(?:t|i18n\.t|i18next\.t)\(\s*["']([^"'\n]+)["']/g;
// Keys stored in data and translated later, e.g. `{ labelKey: "health.operational" }`.
const LABEL_KEY_RE = /labelKey:\s*["']([^"'\n]+)["']/g;
const PARTNER_KEY_RE = /partnerPromotionKey:\s*["']([^"'\n]+)["']/g;

// `partnerPromotionKey` values that are not promotion text keys.
const PARTNER_KEY_ALLOWLIST = new Set([
  // OAuth-mode flag of the Google official Gemini preset
  // (src/config/geminiProviderPresets.ts), read by GeminiFormFields.tsx.
  "google-official",
]);

// Kept inline on purpose (see DEVEX-02/DEVEX-03): no shared helper module.
function flatten(
  value: unknown,
  prefix = "",
  out: Record<string, unknown> = {},
): Record<string, unknown> {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    for (const [key, child] of Object.entries(value)) {
      flatten(child, prefix ? `${prefix}.${key}` : key, out);
    }
  } else {
    out[prefix] = value;
  }
  return out;
}

function loadLocale(locale: string): Record<string, unknown> {
  const file = path.join(LOCALES_DIR, `${locale}.json`);
  return flatten(JSON.parse(fs.readFileSync(file, "utf8")));
}

function listSourceFiles(dir: string, recursive: boolean): string[] {
  const files: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (recursive) files.push(...listSourceFiles(full, true));
    } else if (/\.tsx?$/.test(entry.name) && !/\.test\./.test(entry.name)) {
      files.push(full);
    }
  }
  return files.sort();
}

interface KeyUse {
  key: string;
  location: string;
}

function collectMatches(files: string[], patterns: RegExp[]): KeyUse[] {
  const uses: KeyUse[] = [];
  for (const file of files) {
    const source = fs.readFileSync(file, "utf8");
    const relative = path.relative(path.resolve(SRC_DIR, ".."), file);
    for (const pattern of patterns) {
      for (const match of source.matchAll(pattern)) {
        const line = source.slice(0, match.index).split("\n").length;
        uses.push({ key: match[1], location: `${relative}:${line}` });
      }
    }
  }
  return uses;
}

function isStringLeaf(flat: Record<string, unknown>, key: string): boolean {
  // A key used with `count` may exist only as plural variants.
  return (
    typeof flat[key] === "string" || typeof flat[`${key}_other`] === "string"
  );
}

const locales = Object.fromEntries(
  LOCALES.map((locale) => [locale, loadLocale(locale)]),
) as Record<(typeof LOCALES)[number], Record<string, unknown>>;

describe("i18n keys used in source", () => {
  it("every literal t()/labelKey key resolves to a string in en.json", () => {
    const uses = collectMatches(listSourceFiles(SRC_DIR, true), [
      T_CALL_RE,
      LABEL_KEY_RE,
    ]);
    // Guard against the scan silently matching nothing.
    expect(uses.length).toBeGreaterThan(1000);

    const missing = uses
      .filter(({ key }) => !isStringLeaf(locales.en, key))
      .map(({ key, location }) => `${location} ${key}`);
    expect(missing).toEqual([]);
  });

  it("every preset partnerPromotionKey has promotion text in all locales", () => {
    const uses = collectMatches(listSourceFiles(CONFIG_DIR, false), [
      PARTNER_KEY_RE,
    ]);
    expect(uses.length).toBeGreaterThan(0);

    const firstUse = new Map<string, string>();
    for (const { key, location } of uses) {
      if (!firstUse.has(key)) firstUse.set(key, location);
    }

    const missing: string[] = [];
    for (const [key, location] of firstUse) {
      if (PARTNER_KEY_ALLOWLIST.has(key)) continue;
      const i18nKey = `providerForm.partnerPromotion.${key}`;
      for (const locale of LOCALES) {
        if (typeof locales[locale][i18nKey] !== "string") {
          missing.push(`${locale}: ${i18nKey} (${location})`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});
