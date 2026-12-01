import fs from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  REVIEW_LOCALES,
  applySheet,
  buildSheet,
  emptyRecord,
  findContexts,
  flagsFor,
  flatten,
  keyStates,
  parseCsv,
  placeholders,
  readStatusBlock,
  reviewStatus,
  statusTable,
  toCsv,
  type ReviewRecord,
} from "../../scripts/lib/i18n-review.mjs";

const root = path.resolve(__dirname, "../..");

const en = {
  common: { save: "Save", hello: "Hello {{name}}", plain: "Settings" },
  intro: { body: "Read <0>the guide</0>, then continue" },
};
const de = {
  common: { save: "Speichern", hello: "Hallo {{name}}", plain: "Settings" },
  intro: { body: "Lies <0>die Anleitung</0> und fahre fort" },
};

describe("CA-07 review sheet", () => {
  it("flags placeholder mismatches, untranslated and overlong strings", () => {
    expect(placeholders("Hi {{ name }}, <0>x</0> <br/>")).toEqual([
      "</0>",
      "<0>",
      "<br/>",
      "{{name}}",
    ]);
    expect(flagsFor("Hello {{name}}", "Hallo")).toContain(
      "placeholders differ",
    );
    expect(flagsFor("Settings", "Settings")).toContain("same as English");
    expect(flagsFor("Codex", "Codex")).toEqual([]);
    expect(flagsFor("Short words here", "x".repeat(40))).toContain(
      "over 2x longer than English",
    );
  });

  it("round-trips through CSV, including commas, quotes and line breaks", () => {
    const rows = buildSheet({
      enFlat: flatten(en),
      trFlat: flatten({
        ...de,
        common: { ...de.common, save: 'Spei,"chern"\nneu' },
      }),
      record: emptyRecord("de"),
      contexts: new Map([["common.save", ["src/a.tsx:1"]]]),
    });
    const parsed = parseCsv(toCsv(rows));
    expect(parsed).toHaveLength(4);
    expect(parsed[0].translation).toBe('Spei,"chern"\nneu');
    expect(parsed[0].context).toBe("src/a.tsx:1");
    expect(parsed[2].flags).toBe("same as English");
    expect(() => parseCsv("key,english\nx,y\n")).toThrow(/no "translation"/);
  });

  it("applies corrections, records reviewed keys and rejects bad rows", () => {
    const enFlat = flatten(en);
    const sheet = parseCsv(
      toCsv(
        buildSheet({
          enFlat,
          trFlat: flatten(de),
          record: emptyRecord("de"),
        }),
      ),
    );
    const byKey = Object.fromEntries(sheet.map((r) => [r.key, r]));
    byKey["common.save"].verdict = "ok";
    byKey["common.plain"].verdict = "fix";
    byKey["common.plain"].correction = "Einstellungen";
    byKey["common.hello"].verdict = "fix";
    byKey["common.hello"].correction = "Hallo"; // drops {{name}}
    byKey["intro.body"].verdict = "fix"; // no correction
    sheet.push({
      key: "gone.key",
      translation: "",
      verdict: "ok",
      correction: "",
    });

    const result = applySheet({
      rows: sheet,
      enFlat,
      localeObj: de,
      record: emptyRecord("de"),
      reviewer: "anna-de",
      date: "2026-12-01",
    });
    expect(result.changes).toEqual([
      { key: "common.plain", from: "Settings", to: "Einstellungen" },
    ]);
    expect(result.accepted).toBe(2);
    expect(result.errors).toEqual([
      "common.hello: correction must keep the placeholders {{name}}",
      'intro.body: verdict "fix" needs a correction',
      "gone.key: no such key (renamed or removed since the sheet was made)",
    ]);
    expect((result.locale.common as Record<string, string>).plain).toBe(
      "Einstellungen",
    );
    expect(de.common.plain).toBe("Settings"); // input untouched
    expect(result.record.reviews).toEqual([
      { reviewer: "anna-de", date: "2026-12-01", accepted: 2, corrected: 1 },
    ]);

    const trFlat = flatten(result.locale);
    expect(reviewStatus(enFlat, trFlat, result.record)).toEqual({
      total: 4,
      reviewed: 2,
      changed: 0,
      new: 2,
    });

    // English changes later → the key is up for review again.
    const enChanged = flatten({
      ...en,
      common: { ...en.common, save: "Save all" },
    });
    expect(keyStates(enChanged, trFlat, result.record).get("common.save")).toBe(
      "changed",
    );
    const next = buildSheet({
      enFlat: enChanged,
      trFlat,
      record: result.record,
    });
    expect(next.map((r) => r.key)).toEqual([
      "common.save",
      "common.hello",
      "intro.body",
    ]);
    expect(next[0].flags).toMatch(/^changed since last review/);
  });

  it("refuses stale sheets and missing reviewer handles", () => {
    const enFlat = flatten(en);
    const rows = [
      {
        key: "common.save",
        translation: "Sichern",
        verdict: "ok",
        correction: "",
      },
    ];
    const args = {
      rows,
      enFlat,
      localeObj: de,
      record: emptyRecord("de"),
      date: "2026-12-01",
    };
    expect(applySheet({ ...args, reviewer: "x" }).errors[0]).toMatch(
      /translation changed since the sheet was made/,
    );
    expect(() => applySheet({ ...args, reviewer: "" })).toThrow(
      /reviewer handle/,
    );
  });
});

describe("CA-07 repository state", () => {
  const records = REVIEW_LOCALES.map((l): ReviewRecord => {
    const p = path.join(root, "docs/dev/i18n-review", `${l}.json`);
    return fs.existsSync(p)
      ? (JSON.parse(fs.readFileSync(p, "utf8")) as ReviewRecord)
      : emptyRecord(l);
  });

  it("docs/dev/i18n-review.md shows the recorded reviews", () => {
    const doc = fs.readFileSync(
      path.join(root, "docs/dev/i18n-review.md"),
      "utf8",
    );
    expect(readStatusBlock(doc)).toBe(statusTable(records));
  });

  it("exports a full sheet for every locale under review, with usage context", () => {
    const enFlat = flatten(
      JSON.parse(
        fs.readFileSync(path.join(root, "src/i18n/locales/en.json"), "utf8"),
      ),
    );
    const contexts = findContexts(path.join(root, "src"), root);
    expect(contexts.get("common.save")?.[0]).toMatch(/^src\/.+\.tsx:\d+$/);
    for (const [i, locale] of REVIEW_LOCALES.entries()) {
      const trFlat = flatten(
        JSON.parse(
          fs.readFileSync(
            path.join(root, `src/i18n/locales/${locale}.json`),
            "utf8",
          ),
        ),
      );
      const rows = buildSheet({ enFlat, trFlat, record: records[i], contexts });
      const status = reviewStatus(enFlat, trFlat, records[i]);
      expect(rows).toHaveLength(status.changed + status.new);
    }
  });
});
