// @vitest-environment node
import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";

/**
 * Every string must exist in all four locales with the same placeholders.
 *
 * en.json is the reference. Plural variants (`key_one`, `key_other`, ...)
 * are compared by their base key, so a locale may use a different set of
 * plural forms than en (e.g. en-only `_one`).
 */

const LOCALES_DIR = path.resolve(__dirname, "../../src/i18n/locales");
const REFERENCE = "en";
const OTHER_LOCALES = ["zh", "zh-TW", "ja"] as const;

// Sponsor text: locales may carry promotion keys that en does not have.
const EXTRA_KEY_EXEMPT_PREFIXES = ["providerForm.partnerPromotion."];

const PLURAL_SUFFIX_RE = /_(zero|one|two|few|many|other)$/;
const PLACEHOLDER_RE = /\{\{\s*([^}]+?)\s*\}\}/g;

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

function placeholdersOf(text: string): string[] {
  // `{{count, number}}` -> `count`
  return Array.from(text.matchAll(PLACEHOLDER_RE), (match) =>
    match[1].split(",")[0].trim(),
  );
}

interface LocaleIndex {
  /** base key -> union of placeholder names over its plural variants */
  placeholders: Map<string, Set<string>>;
  problems: string[];
}

function indexLocale(locale: string): LocaleIndex {
  const placeholders = new Map<string, Set<string>>();
  const problems: string[] = [];
  for (const [key, value] of Object.entries(loadLocale(locale))) {
    if (typeof value !== "string") {
      problems.push(`${locale}: ${key}: value is not a string`);
      continue;
    }
    const base = key.replace(PLURAL_SUFFIX_RE, "");
    const names = placeholders.get(base) ?? new Set<string>();
    for (const name of placeholdersOf(value)) names.add(name);
    placeholders.set(base, names);
  }
  return { placeholders, problems };
}

function formatSet(names: Set<string>): string {
  return `{${[...names].sort().join(", ")}}`;
}

function sameSet(a: Set<string>, b: Set<string>): boolean {
  return a.size === b.size && [...a].every((name) => b.has(name));
}

function isExemptExtraKey(key: string): boolean {
  return EXTRA_KEY_EXEMPT_PREFIXES.some((prefix) => key.startsWith(prefix));
}

describe("locale parity", () => {
  it(`zh, zh-TW and ja match ${REFERENCE}.json keys and placeholders`, () => {
    const reference = indexLocale(REFERENCE);
    const problems = [...reference.problems];
    expect(reference.placeholders.size).toBeGreaterThan(1000);

    for (const locale of OTHER_LOCALES) {
      const current = indexLocale(locale);
      problems.push(...current.problems);

      for (const [key, expected] of reference.placeholders) {
        const actual = current.placeholders.get(key);
        if (!actual) {
          problems.push(`${locale}: ${key}: missing`);
        } else if (!sameSet(actual, expected)) {
          problems.push(
            `${locale}: ${key}: placeholders ${formatSet(actual)} differ from ${REFERENCE} ${formatSet(expected)}`,
          );
        }
      }

      for (const key of current.placeholders.keys()) {
        if (!reference.placeholders.has(key) && !isExemptExtraKey(key)) {
          problems.push(`${locale}: ${key}: not in ${REFERENCE}`);
        }
      }
    }

    expect(problems).toEqual([]);
  });
});
