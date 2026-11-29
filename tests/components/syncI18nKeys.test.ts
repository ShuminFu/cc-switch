import { describe, expect, it } from "vitest";
import en from "@/i18n/locales/en.json";

// The shared sync components (REF-15) build their keys as `${prefix}.<suffix>`,
// which `pnpm check:i18n` cannot see. Pin the suffixes they use here.
const SHARED_SUFFIXES = [
  "testSuccess",
  "testFailed",
  "saveFailed",
  "saveAndTestSuccess",
  "saveAndTestFailed",
  "unsavedChanges",
  "fetchRemoteFailed",
  "uploadSuccess",
  "uploadFailed",
  "noRemoteData",
  "incompatibleVersion",
  "downloadSuccess",
  "downloadFailed",
  "lastSync",
  "autoSyncLastErrorTitle",
  "autoSyncLastErrorHint",
  "test",
  "testing",
  "save",
  "saving",
  "unsaved",
  "saved",
  "upload",
  "uploading",
  "download",
  "downloading",
  "fetchingRemote",
  "saveBeforeSync",
  "confirmUpload.title",
  "confirmUpload.content",
  "confirmUpload.dbItem",
  "confirmUpload.skillsItem",
  "confirmUpload.targetPath",
  "confirmUpload.existingData",
  "confirmUpload.deviceName",
  "confirmUpload.createdAt",
  "confirmUpload.warning",
  "confirmUpload.confirm",
  "confirmDownload.title",
  "confirmDownload.deviceName",
  "confirmDownload.createdAt",
  "confirmDownload.artifacts",
  "confirmDownload.warning",
  "confirmDownload.confirm",
];

// Only rendered for WebDAV (`detailed` dialogs).
const DETAILED_SUFFIXES = [
  "confirmUpload.path",
  "confirmUpload.dbCompat",
  "confirmUpload.legacyNotice",
  "confirmDownload.path",
  "confirmDownload.dbCompat",
  "confirmDownload.legacyNotice",
];

function lookup(key: string): unknown {
  return key
    .split(".")
    .reduce<unknown>(
      (node, part) =>
        node && typeof node === "object"
          ? (node as Record<string, unknown>)[part]
          : undefined,
      en,
    );
}

describe("sync backend i18n keys", () => {
  it.each([
    ["settings.webdavSync", [...SHARED_SUFFIXES, ...DETAILED_SUFFIXES]],
    ["settings.s3Sync", SHARED_SUFFIXES],
  ] as const)("%s has every key the shared components use", (prefix, keys) => {
    const missing = keys.filter(
      (suffix) => typeof lookup(`${prefix}.${suffix}`) !== "string",
    );
    expect(missing).toEqual([]);
  });
});
