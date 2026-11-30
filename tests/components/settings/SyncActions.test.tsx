import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SyncActions } from "@/components/settings/sync/SyncActions";

const base = {
  lastSyncDisplay: "2026-11-30 10:00",
  showAutoSyncError: false,
  lastError: null,
  actionState: "idle" as const,
  dirty: false,
  justSaved: false,
  hasSavedConfig: true,
  onTest: vi.fn(),
  onSave: vi.fn(),
  onUpload: vi.fn(),
  onDownload: vi.fn(),
};

const KEYS = [
  "lastSync",
  "autoSyncLastErrorTitle",
  "autoSyncLastErrorHint",
  "testing",
  "test",
  "saving",
  "save",
  "unsaved",
  "saved",
  "fetchingRemote",
  "uploading",
  "upload",
  "downloading",
  "download",
  "saveBeforeSync",
];

describe("SyncActions (REF-21)", () => {
  it.each(["webdavSync", "s3Sync"] as const)(
    "every templated key exists for %s in all locales",
    (section) => {
      for (const locale of [en, zh, ja, zhTW] as Record<string, any>[]) {
        for (const key of KEYS) {
          expect(
            locale.settings[section][key],
            `${section}.${key}`,
          ).toBeTruthy();
        }
      }
    },
  );

  it("uses the given prefix and wires the four actions", () => {
    render(<SyncActions i18nPrefix="settings.s3Sync" {...base} />);
    expect(screen.getByText("settings.s3Sync.lastSync")).toBeInTheDocument();
    fireEvent.click(
      screen.getByRole("button", { name: "settings.s3Sync.test" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "settings.s3Sync.save" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "settings.s3Sync.upload" }),
    );
    fireEvent.click(
      screen.getByRole("button", { name: "settings.s3Sync.download" }),
    );
    expect(base.onTest).toHaveBeenCalled();
    expect(base.onSave).toHaveBeenCalled();
    expect(base.onUpload).toHaveBeenCalled();
    expect(base.onDownload).toHaveBeenCalled();
  });

  it("requires a saved config before syncing and shows unsaved state", () => {
    render(
      <SyncActions
        i18nPrefix="settings.webdavSync"
        {...base}
        hasSavedConfig={false}
        dirty
      />,
    );
    expect(
      screen.getByRole("button", { name: "settings.webdavSync.upload" }),
    ).toBeDisabled();
    expect(
      screen.getByText("settings.webdavSync.saveBeforeSync"),
    ).toBeInTheDocument();
    expect(screen.getByText("settings.webdavSync.unsaved")).toBeInTheDocument();
  });

  it("shows the fetching label on both sync buttons and disables everything while busy", () => {
    render(
      <SyncActions
        i18nPrefix="settings.webdavSync"
        {...base}
        actionState="fetching_remote"
      />,
    );
    expect(
      screen.getAllByText("settings.webdavSync.fetchingRemote"),
    ).toHaveLength(2);
    for (const button of screen.getAllByRole("button"))
      expect(button).toBeDisabled();
  });
});
