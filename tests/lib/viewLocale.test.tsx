/**
 * CCS-1103: copy of lazily loaded views lives in the `views` feature; a
 * lazy view loads it with its chunk and a missing key loads it on demand.
 */
import { Suspense } from "react";
import { render, screen } from "@testing-library/react";
import { useTranslation } from "react-i18next";
import { describe, expect, it, vi } from "vitest";
import viewsJa from "@/i18n/features/views/ja.json";

vi.unmock("@/i18n/lazyView");

// A fresh i18next instance for src/i18n, as in the real app.
vi.mock("i18next", async (importOriginal) => {
  const actual = await importOriginal<typeof import("i18next")>();
  return { ...actual, default: actual.default.createInstance() };
});

// A key that only lazy views use.
const KEY = "settings.tabGeneral";
const jaText = (viewsJa as { settings: { tabGeneral: string } }).settings
  .tabGeneral;

function Label() {
  const { t } = useTranslation();
  return <p>{t(KEY)}</p>;
}

describe("views locale (CCS-1103)", () => {
  it("is not in the main locale and arrives with a lazy view", async () => {
    window.localStorage.setItem("language", "ja");
    const { default: i18n, i18nReady } = await import("@/i18n");
    const { lazyView } = await import("@/i18n/lazyView");
    await i18nReady;
    expect(i18n.exists(KEY)).toBe(false);

    const View = lazyView(async () => ({ default: Label }));
    render(
      <Suspense fallback={null}>
        <View />
      </Suspense>,
    );
    // The view renders only once its copy is there: never the raw key.
    expect(await screen.findByText(jaText)).toBeVisible();
    expect(screen.queryByText(KEY)).toBeNull();
    window.localStorage.removeItem("language");
  });

  it("a missing key loads the views copy", async () => {
    const { default: i18n, i18nReady } = await import("@/i18n");
    await i18nReady;
    await i18n.changeLanguage("de");
    i18n.t("settings.tabAdvanced");
    await vi.waitFor(() =>
      expect(i18n.exists("settings.tabAdvanced")).toBe(true),
    );
  });
});
