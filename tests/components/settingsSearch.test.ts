// UX-08: settings search runs on translated text and covers every tab.
import { renderHook } from "@testing-library/react";
import i18n from "i18next";
import { beforeAll, describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import {
  SETTINGS_SEARCH_INDEX,
  searchSettings,
} from "@/components/settings/settingsSearchIndex";
import { useDebouncedSave } from "@/hooks/useDebouncedSave";

beforeAll(() => {
  i18n.addResourceBundle("en", "translation", en, true, true);
  i18n.addResourceBundle("ja", "translation", ja, true, true);
});
const tEn = (key: string) => i18n.getFixedT("en")(key);
const tJa = (key: string) => i18n.getFixedT("ja")(key);

describe("searchSettings", () => {
  it("indexes every tab and only existing keys", () => {
    const tabs = new Set(SETTINGS_SEARCH_INDEX.map((e) => e.tab));
    expect([...tabs].sort()).toEqual(
      ["about", "advanced", "auth", "general", "proxy", "usage"].sort(),
    );
    for (const entry of SETTINGS_SEARCH_INDEX) {
      for (const key of [entry.titleKey, ...(entry.extraKeys ?? [])]) {
        expect(tEn(key), key).not.toBe(key);
      }
    }
  });

  it("finds settings in any tab by their translated text", () => {
    const ids = (q: string, t = tEn) =>
      searchSettings(q, t).map((e) => `${e.tab}:${e.id}`);
    expect(ids("log")).toContain("advanced:logConfig");
    expect(ids("theme")).toContain("general:theme");
    expect(ids("failover")).toContain("proxy:failover");
    expect(ids("update")).toContain("about:updates");
    expect(ids("")).toEqual([]);
    // Searches run in the UI language.
    expect(ids(tJa("settings.theme"), tJa)).toContain("general:theme");
  });
});

describe("useDebouncedSave", () => {
  it("debounces, and flushes a pending save on unmount", () => {
    vi.useFakeTimers();
    try {
      const save = vi.fn();
      const { result, unmount } = renderHook(() => useDebouncedSave(save, 500));
      result.current.schedule();
      result.current.schedule();
      vi.advanceTimersByTime(400);
      expect(save).not.toHaveBeenCalled();
      vi.advanceTimersByTime(200);
      expect(save).toHaveBeenCalledTimes(1);

      result.current.schedule();
      unmount();
      expect(save).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
