// I18N-05: plural keys resolve per language, and formatting follows the UI
// language rather than the OS locale.
import { renderHook } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import {
  compareStrings,
  formatDateTime,
  formatNumber,
  formatRelativeTime,
  formatUsd,
  localeForLanguage,
} from "@/lib/locale";
import { formatRelativeTime as formatSessionRelativeTime } from "@/components/sessions/utils";

const tEn = (key: string, opts?: Record<string, unknown>) =>
  i18n.getFixedT("en")(key, opts);
const tJa = (key: string, opts?: Record<string, unknown>) =>
  i18n.getFixedT("ja")(key, opts);

describe("plural keys (I18N-05)", () => {
  const original = i18n.language;
  beforeAll(async () => {
    i18n.addResourceBundle("en", "translation", en, true, true);
    i18n.addResourceBundle("ja", "translation", ja, true, true);
  });
  afterAll(async () => {
    await i18n.changeLanguage(original);
  });

  it("en picks _one for 1 and _other otherwise", () => {
    expect(tEn("skills.updatesFound", { count: 1 })).toBe(
      "1 skill has an update available",
    );
    expect(tEn("skills.updatesFound", { count: 3 })).toBe(
      "3 skills have updates available",
    );
    expect(tEn("mcp.serverCount", { count: 1 })).toBe(
      "1 MCP server configured",
    );
    expect(tEn("mcp.serverCount", { count: 0 })).toBe(
      "0 MCP servers configured",
    );
  });

  it("ja uses its single _other form for every count", () => {
    const one = tJa("skills.updatesFound", { count: 1 });
    const many = tJa("skills.updatesFound", { count: 5 });
    expect(one).toBe(ja.skills.updatesFound_other.replace("{{count}}", "1"));
    expect(many).toBe(ja.skills.updatesFound_other.replace("{{count}}", "5"));
  });

  it("no en string uses the '(s)' shortcut any more", () => {
    const flat = JSON.stringify(en);
    expect(flat).not.toMatch(/\w\(s\)/);
  });
});

describe("locale-aware formatting (I18N-05)", () => {
  it("maps every UI language, including ja", () => {
    expect(localeForLanguage("zh")).toBe("zh-CN");
    expect(localeForLanguage("zh-TW")).toBe("zh-TW");
    expect(localeForLanguage("ja")).toBe("ja-JP");
    expect(localeForLanguage("en")).toBe("en-US");
    expect(localeForLanguage(undefined)).toBe("en-US");
  });

  it("dates follow the UI language, not the OS locale", async () => {
    // The OS locale of the test runner never changes; only the UI language
    // does, and the output follows it.
    const when = Date.UTC(2026, 0, 31, 12, 0, 0);
    const original = i18n.language;
    try {
      await i18n.changeLanguage("ja");
      const ja = formatDateTime(when, undefined, { timeZone: "UTC" });
      expect(ja).toBe(
        new Date(when).toLocaleString("ja-JP", { timeZone: "UTC" }),
      );
      expect(ja).toContain("2026/1/31");

      await i18n.changeLanguage("en");
      expect(formatDateTime(when, undefined, { timeZone: "UTC" })).toContain(
        "1/31/2026",
      );
    } finally {
      await i18n.changeLanguage(original);
    }
  });

  it("numbers, currency, relative time and sorting use the given locale", () => {
    expect(formatNumber(1234567, "en-US")).toBe("1,234,567");
    expect(formatUsd(1.5, "ja-JP", 2)).toBe("$1.50");
    expect(formatUsd(1.5, "zh-CN", 4)).toBe("$1.5000");
    const now = Date.UTC(2026, 0, 31);
    expect(formatRelativeTime(now - 5 * 60000, "en-US", now)).toBe(
      "5 minutes ago",
    );
    expect(formatRelativeTime(now - 5 * 60000, "ja-JP", now)).toBe("5 分前");
    expect(formatRelativeTime(now - 14 * 86400000, "en-US", now, "day")).toBe(
      "14 days ago",
    );
    expect(
      ["b10", "a", "b2"].sort((a, b) => compareStrings(a, b, "en-US")),
    ).toEqual(["a", "b2", "b10"]);
  });

  it("session relative times come from the UI language", async () => {
    const original = i18n.language;
    const now = Date.UTC(2026, 0, 31);
    const t = vi.fn((key: string) => key);
    try {
      await i18n.changeLanguage("ja");
      expect(formatSessionRelativeTime(now - 3 * 3600000, t, now)).toBe(
        "3 時間前",
      );
      expect(formatSessionRelativeTime(now - 10000, t, now)).toBe(
        "sessionManager.justNow",
      );
    } finally {
      await i18n.changeLanguage(original);
    }
  });

  it("useAppLocale re-reads the UI language", async () => {
    const { useAppLocale } = await import("@/hooks/useAppLocale");
    const { result } = renderHook(() => useAppLocale());
    expect(typeof result.current.locale).toBe("string");
    expect(result.current.formatNumber(1000)).toMatch(/1.?000/);
  });
});
