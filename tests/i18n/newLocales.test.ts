import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import i18n from "i18next";
import { ensureLanguageLoaded, getInitialLanguage } from "@/i18n";
import {
  LANGUAGE_OPTIONS,
  SUPPORTED_LANGUAGES,
  detectSystemLanguage,
  isLanguage,
  matchLanguage,
} from "@/i18n/languages";
import {
  formatTokensShort,
  getLocaleFromLanguage,
} from "@/components/usage/format";

const localeDir = path.resolve(__dirname, "../../src/i18n/locales");
const NEW_LOCALES = ["fr", "es", "ko", "pt-BR"] as const;

function flatten(obj: unknown, prefix = "", out = new Map<string, string>()) {
  if (obj && typeof obj === "object") {
    for (const [k, v] of Object.entries(obj as Record<string, unknown>)) {
      flatten(v, prefix ? `${prefix}.${k}` : k, out);
    }
  } else if (typeof obj === "string") {
    out.set(prefix, obj);
  }
  return out;
}

const read = (locale: string) =>
  flatten(
    JSON.parse(fs.readFileSync(path.join(localeDir, `${locale}.json`), "utf8")),
  );

const placeholders = (s: string) =>
  [...s.matchAll(/\{\{\s*([\w.]+)\s*\}\}/g)].map((m) => m[1]).sort();

describe("UX-14: French, Spanish, Korean and Brazilian Portuguese", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    window.localStorage.removeItem("language");
  });

  it("ships one locale file per supported language", () => {
    const files = fs
      .readdirSync(localeDir)
      .filter((f) => f.endsWith(".json"))
      .map((f) => f.slice(0, -5))
      .sort();
    expect(files).toEqual([...SUPPORTED_LANGUAGES].sort());
    expect(LANGUAGE_OPTIONS.map((o) => o.code)).toEqual([
      ...SUPPORTED_LANGUAGES,
    ]);
  });

  const en = read("en");

  it.each(NEW_LOCALES)(
    "%s has every key with the same placeholders",
    (locale) => {
      const tr = read(locale);
      expect([...tr.keys()].sort()).toEqual([...en.keys()].sort());
      for (const [key, value] of en) {
        expect(placeholders(tr.get(key) ?? ""), `${locale}: ${key}`).toEqual(
          placeholders(value),
        );
      }
    },
  );

  it.each(NEW_LOCALES)("%s is a real translation", (locale) => {
    const tr = read(locale);
    let same = 0;
    for (const [key, value] of en) {
      const v = tr.get(key) ?? "";
      if (value.trim()) {
        expect(v.trim(), `${locale}: ${key} is empty`).not.toBe("");
      }
      // No Chinese text leaking in (Korean uses Hangul, not CJK ideographs).
      expect(/[一-鿿]/.test(v) && !/[一-鿿]/.test(value)).toBe(false);
      if (v === value) same += 1;
    }
    // Brand names, units and code samples stay as they are; the rest is translated.
    expect(same / en.size).toBeLessThan(0.15);
  });

  it.each([
    ["fr-FR", "fr"],
    ["fr_CA", "fr"],
    ["es-419", "es"],
    ["es-MX", "es"],
    ["ko-KR", "ko"],
    ["pt-BR", "pt-BR"],
    ["pt-PT", "pt-BR"],
    ["pt", "pt-BR"],
    ["zh-Hant-HK", "zh-TW"],
    ["en-GB", "en"],
  ])("maps the system locale %s to %s", (locale, expected) => {
    expect(matchLanguage(locale)).toBe(expected);
  });

  it("ignores unsupported locales and picks the first supported one", () => {
    expect(matchLanguage("it-IT")).toBeUndefined();
    expect(detectSystemLanguage(["it-IT", "nl", "ko-KR", "en-US"])).toBe("ko");
    expect(detectSystemLanguage(["it-IT"])).toBeUndefined();
  });

  it("auto-selects the system language on first run", () => {
    vi.stubGlobal("navigator", { language: "pt-BR", languages: ["pt-BR"] });
    expect(getInitialLanguage()).toBe("pt-BR");
    vi.stubGlobal("navigator", {
      language: "it-IT",
      languages: ["it-IT", "es-ES"],
    });
    expect(getInitialLanguage()).toBe("es");
    vi.stubGlobal("navigator", { language: "it-IT", languages: ["it-IT"] });
    expect(getInitialLanguage()).toBe("en");
  });

  it("honours a stored preference and rejects unknown ones", () => {
    window.localStorage.setItem("language", "ko");
    expect(getInitialLanguage()).toBe("ko");
    expect(isLanguage("pt-BR")).toBe(true);
    expect(isLanguage("pt")).toBe(false);
  });

  it.each(NEW_LOCALES)("loads the %s bundle on demand", async (locale) => {
    await ensureLanguageLoaded(locale);
    expect(i18n.hasResourceBundle(locale, "translation")).toBe(true);
    expect(i18n.getResource(locale, "translation", "common.save")).toBe(
      read(locale).get("common.save"),
    );
  });

  it("formats numbers and dates for the new languages", () => {
    expect(getLocaleFromLanguage("fr")).toBe("fr-FR");
    expect(getLocaleFromLanguage("es")).toBe("es-ES");
    expect(getLocaleFromLanguage("ko")).toBe("ko-KR");
    expect(getLocaleFromLanguage("pt-BR")).toBe("pt-BR");
    expect(formatTokensShort(12_345, "ko")).toBe("1.2만");
    expect(formatTokensShort(123_456_789, "ko")).toBe("1.23억");
  });
});
