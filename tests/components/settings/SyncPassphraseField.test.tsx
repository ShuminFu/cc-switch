import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SyncPassphraseField } from "@/components/settings/SyncPassphraseField";

describe("SyncPassphraseField (FEAT-12)", () => {
  it("warns that keys are left out of uploads when no passphrase is set", () => {
    render(<SyncPassphraseField value="" onSave={vi.fn()} />);
    expect(
      screen.getByText("settings.syncEncryption.secretsStrippedHint"),
    ).toBeInTheDocument();
  });

  it("hides the warning once a passphrase is set", () => {
    render(<SyncPassphraseField value="hunter2" onSave={vi.fn()} />);
    expect(
      screen.queryByText("settings.syncEncryption.secretsStrippedHint"),
    ).not.toBeInTheDocument();
  });

  it("the warning is translated in every locale", () => {
    for (const l of [en, zh, ja, zhTW] as any[]) {
      expect(l.settings.syncEncryption.secretsStrippedHint).toBeTruthy();
    }
  });
});
