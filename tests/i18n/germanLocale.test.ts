import { afterEach, describe, expect, it, vi } from "vitest";
import { getInitialLanguage, ensureLanguageLoaded } from "@/i18n";
import i18n from "i18next";
import { getLocaleFromLanguage } from "@/components/usage/format";

describe("FEAT-14: German locale", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    window.localStorage.removeItem("language");
  });

  it("auto-selects German for a de-* system locale", () => {
    vi.stubGlobal("navigator", { language: "de-AT", languages: ["de-AT"] });
    expect(getInitialLanguage()).toBe("de");
  });

  it("honours a stored German preference", () => {
    window.localStorage.setItem("language", "de");
    expect(getInitialLanguage()).toBe("de");
  });

  it("formats dates with the German locale", () => {
    expect(getLocaleFromLanguage("de")).toBe("de-DE");
  });

  it("loads the German bundle on demand", async () => {
    await ensureLanguageLoaded("de");
    expect(i18n.hasResourceBundle("de", "translation")).toBe(true);
    expect(i18n.getResource("de", "translation", "common.undo")).toBe(
      "Rückgängig",
    );
  });
});
