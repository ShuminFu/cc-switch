import fs from "node:fs";
import path from "node:path";
import i18next from "i18next";
import { describe, expect, it } from "vitest";

const SRC_DIR = path.resolve(__dirname, "..", "..", "src");
const LOCALES_DIR = path.join(SRC_DIR, "i18n", "locales");

const REFERENCE_LOCALE = "en";
const LOCALES = ["en", "zh", "zh-TW", "ja"] as const;
type Locale = (typeof LOCALES)[number];

/** Dotted-path prefixes a locale may define beyond en.json. */
export const ALLOW_EXTRA: Partial<Record<Locale, readonly string[]>> = {
  // Partner promotions are curated per market and are not translations of en.
  "zh-TW": ["providerForm.partnerPromotion."],
};

/** Keys whose value may be blank: the input intentionally shows no placeholder. */
export const ALLOW_EMPTY: readonly string[] = [
  "providerForm.modelPlaceholder",
  "providerForm.smallModelPlaceholder",
  "providerForm.haikuModelPlaceholder",
];

const T_CALL_RE = /(?<![\w$.])(?:i18n\.)?t\(\s*(["'])([A-Za-z0-9_.-]+)\1/g;
const PLACEHOLDER_RE = /\{\{\s*([\w.]+)[^}]*\}\}/g;
// Strings are matched first so that `//` or `/*` inside them is not taken as a comment.
const STRING_OR_COMMENT_RE =
  /("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\[\s\S]|[^`\\])*`)|\/\/[^\n]*|\/\*[\s\S]*?\*\//g;

type NodeType = "string" | "object" | "array" | "number" | "boolean" | "null";

interface FlatLocale {
  types: Map<string, NodeType>;
  strings: Map<string, string>;
}

const nodeType = (value: unknown): NodeType => {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value as NodeType;
};

function flatten(
  node: Record<string, unknown>,
  prefix = "",
  out: FlatLocale = { types: new Map(), strings: new Map() },
): FlatLocale {
  for (const [key, value] of Object.entries(node)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    const type = nodeType(value);
    out.types.set(fullKey, type);
    if (type === "object") {
      flatten(value as Record<string, unknown>, fullKey, out);
    } else if (type === "string") {
      out.strings.set(fullKey, value as string);
    }
  }
  return out;
}

const loadLocale = (locale: Locale): Record<string, unknown> =>
  JSON.parse(fs.readFileSync(path.join(LOCALES_DIR, `${locale}.json`), "utf8"));

const raw = Object.fromEntries(
  LOCALES.map((locale) => [locale, loadLocale(locale)]),
) as Record<Locale, Record<string, unknown>>;
const flat = Object.fromEntries(
  LOCALES.map((locale) => [locale, flatten(raw[locale])]),
) as Record<Locale, FlatLocale>;
const reference = flat[REFERENCE_LOCALE];

const isAllowedExtra = (locale: Locale, key: string) =>
  (ALLOW_EXTRA[locale] ?? []).some(
    (prefix) => key.startsWith(prefix) || `${key}.` === prefix,
  );

const placeholders = (value: string) =>
  [...new Set([...value.matchAll(PLACEHOLDER_RE)].map((m) => m[1]))].sort();

/** Blank out comments while keeping offsets, so reported line numbers stay accurate. */
const blankComments = (source: string) =>
  source.replace(STRING_OR_COMMENT_RE, (match, literal: string | undefined) =>
    literal !== undefined ? match : match.replace(/[^\n]/g, " "),
  );

function collectSourceFiles(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const fullPath = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      if (fullPath !== LOCALES_DIR) collectSourceFiles(fullPath, out);
    } else if (/\.tsx?$/.test(entry.name) && !/\.test\./.test(entry.name)) {
      out.push(fullPath);
    }
  }
  return out;
}

const keyExistsInReference = (key: string) =>
  reference.types.has(key) ||
  reference.strings.has(`${key}_one`) ||
  reference.strings.has(`${key}_other`);

describe("locale parity", () => {
  const others = LOCALES.filter((locale) => locale !== REFERENCE_LOCALE);

  it.each(others)("%s has the same keys as en", (locale) => {
    const target = flat[locale].types;
    const missing = [...reference.types.keys()]
      .filter((key) => !target.has(key))
      .map((key) => `${locale}: missing ${key}`);
    const extra = [...target.keys()]
      .filter((key) => !reference.types.has(key))
      .filter((key) => !isAllowedExtra(locale, key))
      .map((key) => `${locale}: unexpected ${key}`);
    expect([...missing, ...extra]).toEqual([]);
  });

  it.each(others)("%s uses the same node types as en", (locale) => {
    const mismatches: string[] = [];
    for (const [key, type] of flat[locale].types) {
      const expected = reference.types.get(key);
      if (expected !== undefined && expected !== type) {
        mismatches.push(`${locale}: ${key} is ${type}, en has ${expected}`);
      }
    }
    expect(mismatches).toEqual([]);
  });

  it.each(others)("%s uses the same {{placeholders}} as en", (locale) => {
    const mismatches: string[] = [];
    for (const [key, value] of flat[locale].strings) {
      const expected = reference.strings.get(key);
      if (expected === undefined) continue;
      const want = placeholders(expected);
      const got = placeholders(value);
      if (want.join(",") !== got.join(",")) {
        mismatches.push(
          `${locale}: ${key} has [${got.join(", ")}], en has [${want.join(", ")}]`,
        );
      }
    }
    expect(mismatches).toEqual([]);
  });

  it("has no blank values outside ALLOW_EMPTY", () => {
    const allowed = new Set(ALLOW_EMPTY);
    const blanks: string[] = [];
    for (const locale of LOCALES) {
      for (const [key, value] of flat[locale].strings) {
        if (value.trim() === "" && !allowed.has(key)) {
          blanks.push(`${locale}: ${key}`);
        }
      }
    }
    expect(blanks).toEqual([]);
  });
});

describe("literal t() keys used in src", () => {
  it("all exist in en.json", () => {
    const missing: string[] = [];
    for (const file of collectSourceFiles(SRC_DIR)) {
      const source = blankComments(fs.readFileSync(file, "utf8"));
      for (const match of source.matchAll(T_CALL_RE)) {
        const key = match[2];
        if (keyExistsInReference(key)) continue;
        const keyOffset = (match.index ?? 0) + match[0].length - key.length - 1;
        const line = source.slice(0, keyOffset).split("\n").length;
        const relative = path.relative(SRC_DIR, file).split(path.sep).join("/");
        missing.push(`src/${relative}:${line} ${key}`);
      }
    }
    expect(missing).toEqual([]);
  });
});

describe("interpolated keys", () => {
  const instance = i18next.createInstance();

  it("render the translated text with call-site values", async () => {
    await instance.init({
      lng: "en",
      fallbackLng: false,
      resources: Object.fromEntries(
        LOCALES.map((locale) => [locale, { translation: raw[locale] }]),
      ),
      interpolation: { escapeValue: false },
    });

    expect(
      instance.t("failover.tooltip.takeoverRequired", { app: "Codex" }),
    ).toBe("Enable Codex routing before turning on failover");
    expect(instance.t("proxy.server.stopFailed", { detail: "boom" })).toBe(
      "Failed to stop routing service: boom",
    );
    expect(
      instance.t("failover.tooltip.takeoverRequired", {
        app: "Codex",
        lng: "ja",
      }),
    ).toContain("Codex");
    expect(
      instance.t("proxy.server.stopFailed", { detail: "boom", lng: "zh-TW" }),
    ).toContain("boom");
  });
});
