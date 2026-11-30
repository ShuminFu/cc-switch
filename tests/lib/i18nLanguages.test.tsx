import fs from "node:fs";
import path from "node:path";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import {
  SUPPORTED_LANGUAGES,
  intlLocale,
  loadLocale,
  matchLanguage,
  nativeLanguageName,
  normalizeLanguage,
} from "@/i18n/languages";
import { LanguageSettings } from "@/components/settings/LanguageSettings";
import de from "@/i18n/locales/de.json";

const localeFiles = fs
  .readdirSync(path.resolve(__dirname, "../../src/i18n/locales"))
  .filter((f) => f.endsWith(".json"))
  .map((f) => f.replace(/\.json$/, ""))
  .sort();

describe("UI languages come from the locale files (CCS-734)", () => {
  it("lists exactly the locale files, keeping the original order first", () => {
    expect([...SUPPORTED_LANGUAGES].sort()).toEqual(localeFiles);
    expect(SUPPORTED_LANGUAGES.slice(0, 4)).toEqual([
      "zh",
      "zh-TW",
      "en",
      "ja",
    ]);
    expect(SUPPORTED_LANGUAGES).toContain("de");
  });

  it("matches OS and stored tags to a supported language", () => {
    expect(matchLanguage("de-AT")).toBe("de");
    expect(matchLanguage("DE")).toBe("de");
    expect(matchLanguage("zh_Hant_HK")).toBe("zh-TW");
    expect(matchLanguage("zh-CN")).toBe("zh");
    expect(matchLanguage("en-GB")).toBe("en");
    expect(matchLanguage("fr-FR")).toBeNull();
    expect(normalizeLanguage("fr-FR")).toBe("zh");
    expect(intlLocale("de")).toBe("de");
    expect(intlLocale("zh")).toBe("zh-CN");
  });

  it("lazily loads the German locale", async () => {
    const module = await loadLocale("de")!;
    expect(module.default).toEqual(de);
    expect(loadLocale("xx")).toBeNull();
  });

  it("offers every language under its own name", async () => {
    const onChange = vi.fn();
    render(<LanguageSettings value="zh" onChange={onChange} />);
    expect(nativeLanguageName("de")).toBe("Deutsch");
    const german = screen.getByRole("button", { name: "Deutsch" });
    expect(german).toHaveAttribute("lang", "de");
    await userEvent.setup().click(german);
    expect(onChange).toHaveBeenCalledWith("de");
    expect(screen.getAllByRole("button")).toHaveLength(localeFiles.length);
  });
});
