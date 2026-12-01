import { commands } from "./bindings/live_config";
import { unwrap } from "@/lib/api/invoke";
import type { AppId } from "./types";

export type {
  ActivityEntry,
  ActivityFile,
  ExternalEdit,
  LiveBackupEntry,
  LiveBackupFile,
  LiveFileDiff,
  RevertOp,
  RevertOutcome,
  SwitchPreview,
} from "./bindings/live_config";

/** Live-config safety: switch preview, external edits, backups, activity log */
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
  listActivity: (limit?: number) =>
    unwrap(commands.listActivityLog(limit ?? null)),
  revertActivity: (id: string, force?: boolean) =>
    unwrap(commands.revertActivity(id, force ?? null)),
};
