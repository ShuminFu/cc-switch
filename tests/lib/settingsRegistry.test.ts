import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  SETTINGS_REGISTRY,
  SETTINGS_SECTION_LABEL_KEYS,
  SETTINGS_TAB_LABEL_KEYS,
  normalizeSearchText,
  searchSettings,
} from "@/lib/settingsRegistry";

const root = path.resolve(__dirname, "../..");
const localeDir = path.join(root, "src/i18n/locales");
const locales = fs
  .readdirSync(localeDir)
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""));

function translator(locale: string) {
  const data = JSON.parse(
    fs.readFileSync(path.join(localeDir, `${locale}.json`), "utf8"),
  );
  return (key: string): string => {
    const value = key
      .split(".")
      .reduce<unknown>(
        (obj, part) =>
          obj && typeof obj === "object"
            ? (obj as Record<string, unknown>)[part]
            : undefined,
        data,
      );
    if (typeof value !== "string") throw new Error(`${locale}: missing ${key}`);
    return value;
  };
}

function walk(dir: string, out: string[] = []): string[] {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walk(full, out);
    else if (/\.tsx$/.test(entry.name)) out.push(full);
  }
  return out;
}

const sources = walk(path.join(root, "src/components")).map((f) =>
  fs.readFileSync(f, "utf8"),
);
const attrValues = (attr: string) =>
  new Set(
    sources.flatMap((src) =>
      [...src.matchAll(new RegExp(`${attr}="([\\w-]+)"`, "g"))].map(
        (m) => m[1],
      ),
    ),
  );

describe("UX-16: settings registry", () => {
  it("has unique ids", () => {
    const ids = SETTINGS_REGISTRY.map((e) => e.id);
    expect(new Set(ids).size).toBe(ids.length);
  });

  it("lists every setting anchor and section in the settings UI", () => {
    const known = new Set(
      SETTINGS_REGISTRY.flatMap((e) => [e.id, e.anchor ?? e.id]),
    );
    for (const id of attrValues("data-setting-id")) {
      expect(known, `data-setting-id="${id}" is not searchable`).toContain(id);
    }
    const sections = new Set(SETTINGS_REGISTRY.map((e) => e.section));
    for (const section of attrValues("data-settings-section")) {
      expect(sections, `section "${section}" is not searchable`).toContain(
        section,
      );
    }
  });

  it("points every entry at something that exists, so deep links land", () => {
    const anchors = attrValues("data-setting-id");
    const sections = attrValues("data-settings-section");
    for (const entry of SETTINGS_REGISTRY) {
      if (entry.section) {
        expect(sections, entry.id).toContain(entry.section);
        expect(
          SETTINGS_SECTION_LABEL_KEYS[entry.section],
          entry.id,
        ).toBeTruthy();
      } else if (entry.tab === "general") {
        expect(anchors, entry.id).toContain(entry.anchor ?? entry.id);
      }
    }
  });

  it.each(locales)(
    "every setting is reachable by its label in %s",
    (locale) => {
      const t = translator(locale);
      for (const key of Object.values(SETTINGS_TAB_LABEL_KEYS)) t(key);
      for (const entry of SETTINGS_REGISTRY) {
        const label = t(entry.labelKey);
        if (entry.descriptionKey) t(entry.descriptionKey);
        const ids = searchSettings(label, t).map((r) => r.entry.id);
        expect(ids, `${locale}: "${label}" → ${entry.id}`).toContain(entry.id);
      }
    },
  );

  it("matches parts of words, any order, case and accents", () => {
    const t = translator("de");
    const ids = searchSettings("SPRACHE", t).map((r) => r.entry.id);
    expect(ids).toContain("language");
    expect(normalizeSearchText("Paramètres")).toBe("parametres");
    const en = translator("en");
    expect(searchSettings("tray minimize", en)[0].entry.id).toBe(
      "minimizeToTray",
    );
    expect(searchSettings("", en)).toEqual([]);
  });

  it("ranks label matches first and shows where a setting lives", () => {
    const en = translator("en");
    const [first] = searchSettings("trash", en);
    expect(first.entry.id).toBe("trash");
    expect(first.path).toBe("Advanced › Trash");
  });
});
