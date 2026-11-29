import { afterAll, beforeAll } from "vitest";
import i18n from "i18next";
import zh from "@/i18n/locales/zh.json";

/**
 * I18N-02: components no longer carry inline Chinese `defaultValue`s, so the
 * global test setup (empty resources) renders raw keys. Test files that
 * assert on real copy or on interpolated values call this to load the real
 * zh bundle for the duration of the file.
 */
export function useRealZhLocale() {
  beforeAll(() => {
    i18n.addResourceBundle("zh", "translation", zh, true, true);
  });
  afterAll(() => {
    i18n.removeResourceBundle("zh", "translation");
    i18n.addResourceBundle("zh", "translation", {});
  });
}
