import i18next from "i18next";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { formatRelativeTime } from "@/components/sessions/utils";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";

/**
 * Count strings are i18next plural keys (CCS-250): en has key_one/key_other,
 * zh, zh-TW and ja have key_other only. These tests resolve them through a
 * real i18next instance with the shipped bundles.
 */

const bundles = { en, zh, "zh-TW": zhTW, ja } as const;
type Lng = keyof typeof bundles;

const i18n = i18next.createInstance();

beforeAll(async () => {
  await i18n.init({
    resources: Object.fromEntries(
      Object.entries(bundles).map(([lng, translation]) => [
        lng,
        { translation },
      ]),
    ),
    lng: "en",
    fallbackLng: "en",
    interpolation: { escapeValue: false },
  });
});

function flatten(
  obj: Record<string, unknown>,
  prefix = "",
  out: Record<string, string> = {},
): Record<string, string> {
  for (const [key, value] of Object.entries(obj)) {
    const full = prefix ? `${prefix}.${key}` : key;
    if (value && typeof value === "object") {
      flatten(value as Record<string, unknown>, full, out);
    } else {
      out[full] = String(value);
    }
  }
  return out;
}

const flat = Object.fromEntries(
  Object.entries(bundles).map(([lng, bundle]) => [lng, flatten(bundle)]),
) as Record<Lng, Record<string, string>>;

const pluralBases = Object.keys(flat.en)
  .filter((key) => key.endsWith("_other"))
  .map((key) => key.slice(0, -"_other".length));

// Values for the other placeholders some count strings use.
const PARAMS = {
  action: "ACTION",
  details: "DETAILS",
  failed: 4,
  limit: 9000,
  list: "LIST",
  name: "NAME",
  owner: "OWNER",
};

const interpolate = (template: string, params: Record<string, unknown>) =>
  template.replace(/\{\{\s*(\w+)\s*\}\}/g, (_, name: string) =>
    String(params[name]),
  );

describe("English count strings agree with the count (CCS-250)", () => {
  const t = (key: string, count: number) =>
    i18n.getFixedT("en")(key, { count });

  it.each(["usage.daysAgo", "sessionManager.daysAgo"])(
    "%s says '1 day ago' and '3 days ago'",
    (key) => {
      expect(t(key, 1)).toBe("1 day ago");
      expect(t(key, 3)).toBe("3 days ago");
    },
  );

  it("uses the singular and plural noun for other counts", () => {
    expect(t("prompts.count", 1)).toBe("1 prompt");
    expect(t("prompts.count", 2)).toBe("2 prompts");
    expect(t("providerForm.fetchModelsSuccess", 1)).toBe("Found 1 model");
    expect(t("mcp.serverCount", 1)).toBe("1 MCP server configured");
    expect(t("mcp.serverCount", 0)).toBe("0 MCP servers configured");
    const tEn = i18n.getFixedT("en");
    expect(tEn("profiles.applyWarnings", { count: 1, details: "x" })).toBe(
      "Project applied with 1 warning:\nx",
    );
  });

  describe("session relative times", () => {
    const NOW = new Date("2026-03-10T12:00:00Z").getTime();
    const tEn = i18n.getFixedT("en");

    afterEach(() => {
      vi.useRealTimers();
    });

    it.each([
      [60_000, "1 min ago"],
      [3 * 60_000, "3 min ago"],
      [3_600_000, "1 hr ago"],
      [5 * 3_600_000, "5 hr ago"],
      [86_400_000, "1 day ago"],
      [3 * 86_400_000, "3 days ago"],
    ])("%i ms ago renders '%s'", (age, expected) => {
      vi.useFakeTimers();
      vi.setSystemTime(NOW);
      expect(formatRelativeTime(NOW - age, tEn)).toBe(expected);
    });
  });
});

describe("plural count strings resolve in every locale (CCS-250)", () => {
  it("finds the plural keys", () => {
    expect(pluralBases.length).toBeGreaterThan(40);
  });

  it.each(["zh", "zh-TW", "ja"] as const)(
    "%s resolves every count through _other",
    (lng) => {
      const t = i18n.getFixedT(lng);
      const wrong = pluralBases.flatMap((base) =>
        [0, 1, 2, 5].flatMap((count) => {
          const params = { ...PARAMS, count };
          const expected = interpolate(flat[lng][`${base}_other`], params);
          const actual = t(base, params);
          return actual === expected ? [] : [`${base} (${count}): ${actual}`];
        }),
      );
      expect(wrong).toEqual([]);
    },
  );

  it("en picks _one for 1 and _other otherwise", () => {
    const t = i18n.getFixedT("en");
    const wrong = pluralBases.flatMap((base) =>
      [0, 1, 2, 5].flatMap((count) => {
        const params = { ...PARAMS, count };
        const form = count === 1 ? "one" : "other";
        const expected = interpolate(flat.en[`${base}_${form}`], params);
        const actual = t(base, params);
        return actual === expected ? [] : [`${base} (${count}): ${actual}`];
      }),
    );
    expect(wrong).toEqual([]);
  });
});
