import { fireEvent, render, screen } from "@testing-library/react";
import i18n from "i18next";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { WindowSettings } from "@/components/settings/WindowSettings";
import type { SettingsFormState } from "@/hooks/useSettingsForm";
import en from "@/i18n/locales/en.json";

const baseSettings: SettingsFormState = {
  showInTray: true,
  minimizeToTrayOnClose: false,
  language: "en",
};

const lightweightTitle = en.settings.lightweightOnClose;

describe("WindowSettings lightweight-on-close toggle", () => {
  let previousLanguage: string;

  beforeAll(async () => {
    previousLanguage = i18n.language;
    i18n.addResourceBundle("en", "translation", en, true, true);
    await i18n.changeLanguage("en");
  });

  afterAll(async () => {
    await i18n.changeLanguage(previousLanguage);
  });

  it("hides the lightweight toggle while minimize-to-tray is off", () => {
    render(<WindowSettings settings={baseSettings} onChange={vi.fn()} />);

    expect(
      screen.getByRole("switch", { name: en.settings.minimizeToTray }),
    ).toBeInTheDocument();
    expect(screen.queryByText(lightweightTitle)).not.toBeInTheDocument();
    expect(
      screen.queryByRole("switch", { name: lightweightTitle }),
    ).not.toBeInTheDocument();
  });

  it("shows the toggle under minimize-to-tray and reports changes", () => {
    const onChange = vi.fn();
    render(
      <WindowSettings
        settings={{ ...baseSettings, minimizeToTrayOnClose: true }}
        onChange={onChange}
      />,
    );

    const toggle = screen.getByRole("switch", { name: lightweightTitle });
    expect(toggle).toHaveAttribute("aria-checked", "false");
    expect(
      screen.getByText(en.settings.lightweightOnCloseDescription),
    ).toBeInTheDocument();

    fireEvent.click(toggle);

    expect(onChange).toHaveBeenCalledWith({ lightweightOnClose: true });
  });

  it("reflects a saved lightweightOnClose value", () => {
    render(
      <WindowSettings
        settings={{
          ...baseSettings,
          minimizeToTrayOnClose: true,
          lightweightOnClose: true,
        }}
        onChange={vi.fn()}
      />,
    );

    expect(
      screen.getByRole("switch", { name: lightweightTitle }),
    ).toHaveAttribute("aria-checked", "true");
  });
});
