import { afterEach, describe, expect, it } from "vitest";
import i18n from "i18next";
import { CommandError } from "@/lib/api/invoke";
import { commandErrorTitle, extractErrorMessage } from "@/utils/errorUtils";

const localized = new CommandError({
  code: "LOCALIZED",
  message: "价格无效 (Invalid price)",
  key: "usage.someUntranslatedKey",
  en: "Invalid price",
});

describe("command error localisation (REF-01)", () => {
  afterEach(async () => {
    await i18n.changeLanguage("zh");
  });

  it("uses the English text in non-Chinese UIs and the original otherwise", async () => {
    await i18n.changeLanguage("en");
    expect(extractErrorMessage(localized)).toBe("Invalid price");
    await i18n.changeLanguage("zh");
    expect(extractErrorMessage(localized)).toBe("价格无效 (Invalid price)");
  });

  it("titles errors by code, falling back to the generic title", async () => {
    await i18n.changeLanguage("en");
    i18n.addResource(
      "en",
      i18n.options.defaultNS?.toString() ?? "translation",
      "errors.code.DATABASE",
      "Database error",
    );
    expect(
      commandErrorTitle(new CommandError({ code: "DATABASE", message: "x" })),
    ).toBe("Database error");
    expect(commandErrorTitle("plain")).toBe(i18n.t("common.error"));
  });
});
