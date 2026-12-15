import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { KNOWN_APP_TYPES } from "@/types/usage";

/**
 * Locale integrity guard.
 *
 * - Every locale must have exactly the same key set as en.json (no missing,
 *   no orphan keys), counting i18next plural forms (key_one, key_other...)
 *   as their base key.
 * - Plural keys carry exactly the forms Intl.PluralRules gives the language
 *   (en: _one and _other; zh, zh-TW, ja: _other), and every en string with
 *   {{count}} is such a pair.
 * - {{placeholders}} must match for each key across locales.
 * - Every literal t("a.b") / i18n.t("a.b") key used in src must exist in
 *   en.json, so new keys cannot ship without translations (missing keys fall
 *   back to the inline defaultValue, which is often Simplified Chinese).
 */

const ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../..",
);
const SRC_DIR = path.join(ROOT, "src");
const LOCALES_DIR = path.join(SRC_DIR, "i18n", "locales");
const LOCALES = ["en", "zh", "zh-TW", "ja"] as const;
const PLURAL_SUFFIXES = ["zero", "one", "two", "few", "many", "other"];
const PLURAL_KEY_RE = new RegExp(`^(.+)_(${PLURAL_SUFFIXES.join("|")})$`);

type FlatLocale = Record<string, unknown>;

function flatten(
  obj: Record<string, unknown>,
  prefix = "",
  out: FlatLocale = {},
): FlatLocale {
  for (const [key, value] of Object.entries(obj)) {
    const full = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object" && !Array.isArray(value)) {
      flatten(value as Record<string, unknown>, full, out);
    } else {
      out[full] = value;
    }
  }
  return out;
}

function diffKeys(base: FlatLocale, other: FlatLocale) {
  return {
    missing: Object.keys(base).filter((k) => !(k in other)),
    orphan: Object.keys(other).filter((k) => !(k in base)),
  };
}

function placeholders(value: unknown): string[] {
  if (typeof value !== "string") return [];
  const names = new Set<string>();
  for (const m of value.matchAll(/\{\{\s*([^}\s,]+)[^}]*\}\}/g)) {
    names.add(m[1]);
  }
  return [...names].sort();
}

function placeholderMismatches(base: FlatLocale, other: FlatLocale): string[] {
  const out: string[] = [];
  for (const key of Object.keys(base)) {
    if (!(key in other)) continue;
    const a = placeholders(base[key]).join(",");
    const b = placeholders(other[key]).join(",");
    if (a !== b) out.push(`${key}: [${a}] vs [${b}]`);
  }
  return out;
}

/** "a.b_one" -> ["a.b", "one"]; null for a key that is not a plural form. */
function splitPluralKey(key: string): [string, string] | null {
  const m = PLURAL_KEY_RE.exec(key);
  return m ? [m[1], m[2]] : null;
}

/** The locale with every plural form folded into its base key. */
function withPluralsFolded(locale: FlatLocale): FlatLocale {
  const out: FlatLocale = {};
  for (const [key, value] of Object.entries(locale)) {
    out[splitPluralKey(key)?.[0] ?? key] = value;
  }
  return out;
}

/**
 * Plural keys need every form i18next can pick for the language, no form it
 * never picks (except the optional _zero), and no bare key next to them.
 */
function pluralFormProblems(
  en: FlatLocale,
  locale: FlatLocale,
  lng: string,
): string[] {
  const forms: string[] = new Intl.PluralRules(lng).resolvedOptions()
    .pluralCategories;
  const bases = new Set(
    [...Object.keys(en), ...Object.keys(locale)].flatMap((key) => {
      const plural = splitPluralKey(key);
      return plural ? [plural[0]] : [];
    }),
  );
  const problems: string[] = [];
  for (const base of [...bases].sort()) {
    for (const form of forms) {
      if (!(`${base}_${form}` in locale)) {
        problems.push(`${base}_${form} is missing`);
      }
    }
    if (base in locale) {
      problems.push(`${base} is also set without a plural suffix`);
    }
  }
  for (const key of Object.keys(locale)) {
    const plural = splitPluralKey(key);
    if (plural && plural[1] !== "zero" && !forms.includes(plural[1])) {
      problems.push(`${key}: ${lng} has no "${plural[1]}" plural form`);
    }
  }
  return problems;
}

/** en strings with {{count}} that are not part of a _one/_other pair. */
function countStringsWithoutPluralPair(en: FlatLocale): string[] {
  return Object.keys(en)
    .filter((key) => placeholders(en[key]).includes("count"))
    .filter((key) => {
      const base = splitPluralKey(key)?.[0];
      return !base || !(`${base}_one` in en && `${base}_other` in en);
    })
    .sort();
}

interface KeyUsage {
  key: string;
  location: string;
  defaultValue?: string;
}

// t("key"), t('key'), t(`key`) (no interpolation), i18n.t("key")
const T_CALL_RE = /(?<![\w$])(?:i18n\.)?t\(\s*(["'`])([A-Za-z0-9_.-]+)\1/g;

function extractKeyUsages(source: string, file: string): KeyUsage[] {
  const out: KeyUsage[] = [];
  for (const m of source.matchAll(T_CALL_RE)) {
    const index = m.index ?? 0;
    const line = source.slice(0, index).split("\n").length;
    // Look at the rest of the call for an inline default (string 2nd arg or
    // defaultValue option) so we can flag Chinese fallbacks.
    const tail = source.slice(index + m[0].length, index + m[0].length + 400);
    const dv =
      /^\s*,\s*(["'`])((?:(?!\1).)*)\1/s.exec(tail)?.[2] ??
      /defaultValue:\s*(["'`])((?:(?!\1).)*)\1/s.exec(
        tail.split(/\)\s*[;,)]/)[0] ?? "",
      )?.[2];
    out.push({ key: m[2], location: `${file}:${line}`, defaultValue: dv });
  }
  return out;
}

function keyExists(en: FlatLocale, key: string): boolean {
  if (key in en) return true;
  // i18next plural forms: t("x", { count }) resolves x_one / x_other
  return PLURAL_SUFFIXES.some((s) => `${key}_${s}` in en);
}

function unknownKeys(en: FlatLocale, usages: KeyUsage[]): KeyUsage[] {
  return usages.filter((u) => !keyExists(en, u.key));
}

const CJK_RE = /[㐀-鿿豈-﫿]/;

function loadLocale(name: string): FlatLocale {
  const raw = fs.readFileSync(path.join(LOCALES_DIR, `${name}.json`), "utf8");
  return flatten(JSON.parse(raw));
}

function listSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) listSourceFiles(full, out);
    else if (
      /\.(ts|tsx|js|jsx)$/.test(entry.name) &&
      !/\.d\.ts$/.test(entry.name)
    )
      out.push(full);
  }
  return out;
}

const locales = Object.fromEntries(
  LOCALES.map((l) => [l, loadLocale(l)]),
) as Record<(typeof LOCALES)[number], FlatLocale>;
const en = locales.en;

const usages = listSourceFiles(SRC_DIR).flatMap((file) =>
  extractKeyUsages(
    fs.readFileSync(file, "utf8"),
    path.relative(ROOT, file).split(path.sep).join("/"),
  ),
);

describe("i18n locale integrity", () => {
  it("finds t() usages in src (sanity)", () => {
    expect(usages.length).toBeGreaterThan(500);
  });

  it.each(LOCALES.filter((l) => l !== "en"))(
    "%s has the same key set as en",
    (locale) => {
      const { missing, orphan } = diffKeys(
        withPluralsFolded(en),
        withPluralsFolded(locales[locale]),
      );
      expect({ missing, orphan }).toEqual({ missing: [], orphan: [] });
    },
  );

  it.each(LOCALES.filter((l) => l !== "en"))(
    "%s uses the same {{placeholders}} as en",
    (locale) => {
      expect(placeholderMismatches(en, locales[locale])).toEqual([]);
    },
  );

  it.each(LOCALES)(
    "%s has exactly the plural forms its language uses",
    (locale) => {
      expect(pluralFormProblems(en, locales[locale], locale)).toEqual([]);
    },
  );

  it("every en string with {{count}} is a _one/_other plural pair", () => {
    expect(countStringsWithoutPluralPair(en)).toEqual([]);
  });

  it.each(LOCALES)("%s values are all strings", (locale) => {
    const bad = Object.entries(locales[locale])
      .filter(([, v]) => typeof v !== "string")
      .map(([k]) => k);
    expect(bad).toEqual([]);
  });

  it("every literal t() key used in src exists in en.json", () => {
    const missing = unknownKeys(en, usages).map(
      (u) => `${u.key} (${u.location})`,
    );
    expect(missing).toEqual([]);
  });

  it("every literal t() key under providers/forms exists in all four locales", () => {
    const formUsages = usages.filter((u) =>
      u.location.startsWith("src/components/providers/forms/"),
    );
    expect(formUsages.length).toBeGreaterThan(100);
    const missing = LOCALES.flatMap((locale) =>
      unknownKeys(locales[locale], formUsages).map(
        (u) => `${locale}: ${u.key} (${u.location})`,
      ),
    );
    expect(missing).toEqual([]);
  });

  it("no Chinese defaultValue is used for a key missing from en.json", () => {
    const bad = unknownKeys(en, usages)
      .filter((u) => u.defaultValue && CJK_RE.test(u.defaultValue))
      .map((u) => `${u.key} (${u.location})`);
    expect(bad).toEqual([]);
  });

  it("every usage app type has a usage.appFilter label", () => {
    const missing = ["all", ...KNOWN_APP_TYPES].filter(
      (app) => !(`usage.appFilter.${app}` in en),
    );
    expect(missing).toEqual([]);
  });
});

describe("i18n integrity checker (self-test)", () => {
  it("detects missing and orphan keys", () => {
    const base = flatten({ a: { b: "x", c: "y" } });
    const other = flatten({ a: { b: "x", d: "z" } });
    expect(diffKeys(base, other)).toEqual({
      missing: ["a.c"],
      orphan: ["a.d"],
    });
  });

  it("compares key sets with plural forms folded into their base key", () => {
    const base = flatten({ a: { n_one: "{{count}} day", n_other: "x" } });
    const other = flatten({ a: { n_other: "{{count}} 天" } });
    expect(diffKeys(base, other)).toEqual({ missing: ["a.n_one"], orphan: [] });
    expect(diffKeys(withPluralsFolded(base), withPluralsFolded(other))).toEqual(
      { missing: [], orphan: [] },
    );
  });

  it("detects missing, foreign and shadowed plural forms", () => {
    const enFlat = flatten({
      a_one: "{{count}} a",
      a_other: "{{count}} as",
      b_one: "{{count}} b",
      b_other: "{{count}} bs",
    });
    expect(pluralFormProblems(enFlat, enFlat, "en")).toEqual([]);
    expect(
      pluralFormProblems(enFlat, flatten({ a_other: "x", b_other: "y" }), "zh"),
    ).toEqual([]);
    expect(
      pluralFormProblems(enFlat, flatten({ a_other: "x", b_other: "y" }), "en"),
    ).toEqual(["a_one is missing", "b_one is missing"]);
    expect(
      pluralFormProblems(
        enFlat,
        flatten({ a_other: "x", a_zero: "none", b: "y", b_one: "z" }),
        "ja",
      ),
    ).toEqual([
      "b_other is missing",
      "b is also set without a plural suffix",
      'b_one: ja has no "one" plural form',
    ]);
  });

  it("detects {{count}} strings without a _one/_other pair", () => {
    const enFlat = flatten({
      paired_one: "{{count}} day ago",
      paired_other: "{{count}} days ago",
      bare: "{{count}} days ago",
      half_other: "{{count}} items",
      noCount: "{{total}} items",
    });
    expect(countStringsWithoutPluralPair(enFlat)).toEqual([
      "bare",
      "half_other",
    ]);
  });

  it("detects placeholder mismatches", () => {
    const base = flatten({ k: "Failed: {{detail}}" });
    const other = flatten({ k: "失败：{{error}}" });
    expect(placeholderMismatches(base, other)).toEqual([
      "k: [detail] vs [error]",
    ]);
  });

  it("detects literal t() keys missing from en", () => {
    const source = [
      'const a = t("known.key");',
      "const b = t('missing.key', { defaultValue: \"代理服务已停止\" });",
      'const c = t("plural.key", { count: 2 });',
      "const d = t(`dynamic.${x}`);",
      'const e = i18n.t("other.missing", "默认");',
      'const f = format("not.a.translation");',
    ].join("\n");
    const found = extractKeyUsages(source, "x.ts");
    expect(found.map((u) => u.key)).toEqual([
      "known.key",
      "missing.key",
      "plural.key",
      "other.missing",
    ]);
    const enFlat = flatten({
      known: { key: "Known" },
      plural: { key_one: "one", key_other: "many" },
    });
    const unknown = unknownKeys(enFlat, found);
    expect(unknown.map((u) => [u.key, u.location, u.defaultValue])).toEqual([
      ["missing.key", "x.ts:2", "代理服务已停止"],
      ["other.missing", "x.ts:5", "默认"],
    ]);
  });
});
