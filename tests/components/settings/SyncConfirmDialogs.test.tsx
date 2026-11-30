import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import ja from "@/i18n/locales/ja.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import type { RemoteSnapshotInfo } from "@/types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

import { SyncUploadDialog } from "@/components/settings/sync/SyncUploadDialog";
import { SyncDownloadDialog } from "@/components/settings/sync/SyncDownloadDialog";

const SHARED = {
  confirmUpload: [
    "title",
    "content",
    "dbItem",
    "skillsItem",
    "targetPath",
    "existingData",
    "deviceName",
    "createdAt",
    "warning",
    "confirm",
  ],
  confirmDownload: [
    "title",
    "deviceName",
    "createdAt",
    "artifacts",
    "warning",
    "confirm",
  ],
};
const WEBDAV_ONLY = {
  confirmUpload: ["path", "dbCompat", "legacyNotice"],
  confirmDownload: ["path", "dbCompat", "legacyNotice"],
};

const LOCALES = [en, zh, ja, zhTW] as Record<string, any>[];

function expectKeys(section: string, groups: Record<string, string[]>): void {
  for (const locale of LOCALES) {
    for (const [group, keys] of Object.entries(groups)) {
      for (const key of keys) {
        expect(
          locale.settings[section]?.[group]?.[key],
          `${section}.${group}.${key}`,
        ).toBeTruthy();
      }
    }
  }
}

const remote = (over: Partial<RemoteSnapshotInfo> = {}): RemoteSnapshotInfo =>
  ({
    deviceName: "laptop",
    createdAt: "2026-11-30T10:00:00Z",
    remotePath: "/cc-switch/v2/default",
    artifacts: ["db.sql", "skills.zip"],
    layout: "current",
    ...over,
  }) as RemoteSnapshotInfo;

describe("sync confirm dialogs (REF-21)", () => {
  it("templated keys exist for both sections in all locales", () => {
    expectKeys("webdavSync", SHARED);
    expectKeys("s3Sync", SHARED);
    expectKeys("webdavSync", WEBDAV_ONLY);
  });

  it("S3 upload omits WebDAV-only rows and shows the overwrite warning", () => {
    render(
      <SyncUploadDialog
        i18nPrefix="settings.s3Sync"
        open
        onClose={vi.fn()}
        onConfirm={vi.fn()}
        targetPath="s3://bucket/root"
        remoteInfo={remote()}
      />,
    );
    expect(screen.getByText("s3://bucket/root")).toBeInTheDocument();
    expect(
      screen.queryByText("settings.s3Sync.confirmUpload.path"),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText("settings.s3Sync.confirmUpload.warning"),
    ).toBeInTheDocument();
  });

  it("WebDAV upload shows details and swaps warning for legacy notice", () => {
    render(
      <SyncUploadDialog
        i18nPrefix="settings.webdavSync"
        open
        onClose={vi.fn()}
        onConfirm={vi.fn()}
        targetPath="/cc-switch/v2/default"
        remoteInfo={remote({ layout: "legacy" })}
        remoteDetails={{ dbCompat: "db-v6" }}
        isLegacy
      />,
    );
    expect(screen.getByText("db-v6")).toBeInTheDocument();
    expect(
      screen.getByText("settings.webdavSync.confirmUpload.path"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.webdavSync.confirmUpload.legacyNotice"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("settings.webdavSync.confirmUpload.warning"),
    ).not.toBeInTheDocument();
  });

  it("upload without remote snapshot shows no warning", () => {
    render(
      <SyncUploadDialog
        i18nPrefix="settings.s3Sync"
        open
        onClose={vi.fn()}
        onConfirm={vi.fn()}
        targetPath="x"
        remoteInfo={null}
      />,
    );
    expect(
      screen.queryByText("settings.s3Sync.confirmUpload.warning"),
    ).not.toBeInTheDocument();
  });

  it("download dialog wires confirm and cancel", () => {
    const onClose = vi.fn();
    const onConfirm = vi.fn();
    render(
      <SyncDownloadDialog
        i18nPrefix="settings.s3Sync"
        open
        onClose={onClose}
        onConfirm={onConfirm}
        remoteInfo={remote({ layout: "legacy" })}
      />,
    );
    expect(screen.getByText("db.sql, skills.zip")).toBeInTheDocument();
    // S3 never shows the legacy notice, even for a legacy layout.
    expect(
      screen.queryByText("settings.s3Sync.confirmDownload.legacyNotice"),
    ).not.toBeInTheDocument();
    fireEvent.click(
      screen.getByText("settings.s3Sync.confirmDownload.confirm"),
    );
    fireEvent.click(screen.getByText("common.cancel"));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("WebDAV download shows legacy notice for legacy layout", () => {
    render(
      <SyncDownloadDialog
        i18nPrefix="settings.webdavSync"
        open
        onClose={vi.fn()}
        onConfirm={vi.fn()}
        remoteInfo={remote({ layout: "legacy" })}
        remoteDetails={{ dbCompat: null }}
      />,
    );
    expect(
      screen.getByText("settings.webdavSync.confirmDownload.legacyNotice"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("settings.webdavSync.confirmDownload.dbCompat"),
    ).not.toBeInTheDocument();
  });
});
