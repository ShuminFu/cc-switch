import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import i18n from "i18next";
import type { TFunction } from "i18next";
import type { FetchedModel } from "@/lib/api/model-fetch";
import { groupModelsByVendor } from "@/components/providers/forms/groupModelsByVendor";
import { sortPresetEntries } from "@/components/providers/forms/ProviderPresetSelector";
import { flattenModels } from "@/components/usage/ModelsDevPickerDialog";
import { fmtUsdTick } from "@/components/usage/format";

/**
 * I18N-05: lists are sorted with the UI language's collator (numeric-aware),
 * not a bare `localeCompare` (OS locale, "Model 10" before "Model 2"), and the
 * usage chart's cost ticks use the locale's currency format.
 */

const model = (id: string, ownedBy?: string): FetchedModel =>
  ({ id, ownedBy }) as FetchedModel;

describe("UI-language collation (I18N-05)", () => {
  const original = i18n.language;
  afterEach(async () => {
    await i18n.changeLanguage(original);
  });

  it("groups fetched models by vendor, vendors in numeric collation order", () => {
    const groups = groupModelsByVendor(
      [
        model("a", "vendor10"),
        model("b", "vendor2"),
        model("c"),
        model("d", "vendor2"),
      ],
      "en-US",
    );
    expect(groups.map(([vendor]) => vendor)).toEqual([
      "Other",
      "vendor2",
      "vendor10",
    ]);
    expect(groups[1][1].map((m) => m.id)).toEqual(["b", "d"]);
  });

  it("defaults to the current UI language", async () => {
    await i18n.changeLanguage("ja");
    const vendors = groupModelsByVendor([
      model("x", "ｂ"),
      model("y", "a"),
    ]).map(([v]) => v);
    expect(vendors).toEqual(
      ["ｂ", "a"].sort(new Intl.Collator("ja-JP", { numeric: true }).compare),
    );
  });

  it("A-Z preset sorting is numeric-aware", () => {
    const t = ((key: string) => key) as unknown as TFunction;
    const entries = ["Relay 10", "Relay 2", "relay 1"].map((name) => ({
      id: name,
      preset: { name } as never,
    }));
    expect(
      sortPresetEntries(entries, "nameAsc", t).map((entry) => entry.id),
    ).toEqual(["relay 1", "Relay 2", "Relay 10"]);
  });

  it("models.dev entries: newest first, then names in collation order", () => {
    const entries = flattenModels({
      acme: {
        id: "acme",
        name: "Acme",
        models: {
          m10: {
            id: "m10",
            name: "Model 10",
            release_date: "2025-01-01",
            cost: { input: 1, output: 1 },
          },
          m2: {
            id: "m2",
            name: "Model 2",
            release_date: "2025-01-01",
            cost: { input: 1, output: 1 },
          },
          newer: {
            id: "newer",
            name: "Zeta",
            release_date: "2025-06-01",
            cost: { input: 1, output: 1 },
          },
        },
      },
    });
    expect(entries.map((e) => e.modelName)).toEqual([
      "Zeta",
      "Model 2",
      "Model 10",
    ]);
  });

  it("cost axis ticks use the locale's currency format", () => {
    expect(fmtUsdTick(1.5, "en-US")).toBe("$1.5");
    expect(fmtUsdTick(2, "en-US")).toBe("$2");
    expect(fmtUsdTick(1234, "en-US")).toBe("$1,234");
    // same formatter as the rest of the app for that locale
    expect(fmtUsdTick(1.5, "ja-JP")).toBe(
      new Intl.NumberFormat("ja-JP", {
        style: "currency",
        currency: "USD",
        currencyDisplay: "narrowSymbol",
        minimumFractionDigits: 0,
        maximumFractionDigits: 2,
      }).format(1.5),
    );
  });

  it("no bare single-argument localeCompare left in src", () => {
    const offenders: string[] = [];
    const walk = (dir: string) => {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) walk(full);
        else if (/\.(ts|tsx)$/.test(entry.name)) {
          fs.readFileSync(full, "utf8")
            .split("\n")
            .forEach((line, i) => {
              if (/\.localeCompare\(\s*[^,()]+(\([^()]*\))?\s*\)/.test(line)) {
                offenders.push(`${path.relative("src", full)}:${i + 1}`);
              }
            });
        }
      }
    };
    walk(path.resolve("src"));
    expect(offenders).toEqual([]);
  });
});
