import { commands } from "./bindings/live_config";
import { unwrap } from "@/lib/api/invoke";
import type { AppId } from "./types";

export type {
  ExternalEdit,
  LiveBackupEntry,
  LiveBackupFile,
  LiveFileDiff,
  SwitchPreview,
} from "./bindings/live_config";

/** Live-config safety: switch preview, external edits, backups */
export const liveConfigApi = {
  previewSwitch: (appId: AppId, providerId: string) =>
    unwrap(commands.previewProviderSwitch(appId, providerId)),
  checkExternalEdits: (appId: AppId) =>
    unwrap(commands.checkLiveExternalEdits(appId)),
  keepExternalEdits: (appId: AppId) =>
    unwrap(commands.keepLiveExternalEdits(appId)),
  importExternalEdits: (appId: AppId) =>
    unwrap(commands.importLiveExternalEdits(appId)),
  discardExternalEdits: (appId: AppId) =>
    unwrap(commands.discardLiveExternalEdits(appId)),
  listBackups: (appId: AppId) => unwrap(commands.listLiveBackups(appId)),
  diffBackup: (appId: AppId, path: string, id: string) =>
    unwrap(commands.diffLiveBackup(appId, path, id)),
  restoreBackup: (appId: AppId, path: string, id: string) =>
    unwrap(commands.restoreLiveBackup(appId, path, id)),
};
