import { act, render, screen } from "@testing-library/react";
import { useTranslation } from "react-i18next";
import { describe, expect, it, vi } from "vitest";
import healthEn from "@/i18n/features/healthDashboard/en.json";
import healthJa from "@/i18n/features/healthDashboard/ja.json";
import healthZhTw from "@/i18n/features/healthDashboard/zh-TW.json";

// A fresh i18next instance for src/i18n, as in the real app.
vi.mock("i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("i18next")>();
  return { ...actual, default: actual.default.createInstance() };
});

function Empty() {
  const { t } = useTranslation();
  return <p>{t("healthDashboard.empty")}</p>;
}

describe("lazy-feature copy follows a language switch (CCS-1034)", () => {
  it("shows the Japanese text right after switching to ja", async () => {
    window.localStorage.setItem("language", "en");
    const { default: i18n, i18nReady } = await import("@/i18n");
    const { loadFeatureLocale } = await import("@/i18n/featureLocales");
    await i18nReady;
    await loadFeatureLocale("healthDashboard");

    render(<Empty />);
    expect(screen.getByText(healthEn.healthDashboard.empty)).toBeVisible();

    // First switch: the feature copy arrives with the locale itself.
    await act(async () => {
      await i18n.changeLanguage("ja");
    });
    expect(screen.getByText(healthJa.healthDashboard.empty)).toBeVisible();

    await act(async () => {
      await i18n.changeLanguage("zh-TW");
    });
    expect(screen.getByText(healthZhTw.healthDashboard.empty)).toBeVisible();

    // Back to a language whose main locale is already loaded.
    await act(async () => {
      await i18n.changeLanguage("ja");
    });
    expect(
      await screen.findByText(healthJa.healthDashboard.empty),
    ).toBeVisible();
    window.localStorage.removeItem("language");
  });

  it("re-renders when a feature bundle is added after the switch", async () => {
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;
    await act(async () => {
      await i18n.changeLanguage("de");
    });
    render(<Empty />);
    const { loadFeatureLocale } = await import("@/i18n/featureLocales");
    // Loaded for the active language only.
    await act(async () => {
      await loadFeatureLocale("healthDashboard");
    });
    const de = (await import("@/i18n/features/healthDashboard/de.json"))
      .default;
    expect(screen.getByText(de.healthDashboard.empty)).toBeVisible();
  });
});
